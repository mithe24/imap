//! Logging through the `log` facade

use std::sync::atomic::{AtomicU8, Ordering};

use log::{Level, LevelFilter};

use crate::error::{Error, Result};

const FILTERS: [LevelFilter; 6] = [
    LevelFilter::Off,
    LevelFilter::Error,
    LevelFilter::Warn,
    LevelFilter::Info,
    LevelFilter::Debug,
    LevelFilter::Trace,
];

const fn index_of(filter: LevelFilter) -> u8 {
    match filter {
        LevelFilter::Off => 0,
        LevelFilter::Error => 1,
        LevelFilter::Warn => 2,
        LevelFilter::Info => 3,
        LevelFilter::Debug => 4,
        LevelFilter::Trace => 5,
    }
}

fn filter_at(index: u8) -> LevelFilter {
    FILTERS[usize::from(index).min(FILTERS.len() - 1)]
}

pub fn parse_level(text: &str) -> Result<LevelFilter> {
    text.trim()
        .parse()
        .map_err(|_| Error::InvalidLogLevel(text.into()))
}

fn is_gpu_target(target: &str) -> bool {
    target
        .split("::")
        .next()
        .is_some_and(|root| root.starts_with("wgpu") || root == "naga")
}

/// Verbosity for this crate and, separately, for the GPU stack.
pub struct LevelPolicy {
    app: AtomicU8,
    gpu: AtomicU8,
}

impl LevelPolicy {
    pub const fn new(app: LevelFilter, gpu: LevelFilter) -> Self {
        Self {
            app: AtomicU8::new(index_of(app)),
            gpu: AtomicU8::new(index_of(gpu)),
        }
    }

    pub fn set(&self, app: LevelFilter, gpu: LevelFilter) {
        self.app.store(index_of(app), Ordering::Relaxed);
        self.gpu.store(index_of(gpu), Ordering::Relaxed);
    }

    pub fn app(&self) -> LevelFilter {
        filter_at(self.app.load(Ordering::Relaxed))
    }

    pub fn gpu(&self) -> LevelFilter {
        filter_at(self.gpu.load(Ordering::Relaxed))
    }

    /// The most verbose of the two; what the `log` facade must let through.
    pub fn max(&self) -> LevelFilter {
        self.app().max(self.gpu())
    }

    pub fn allows(&self, target: &str, level: Level) -> bool {
        let limit = if is_gpu_target(target) {
            self.gpu()
        } else {
            self.app()
        };
        level <= limit
    }
}

#[cfg(target_arch = "wasm32")]
mod console {
    use log::{Level, LevelFilter, Log, Metadata, Record};
    use wasm_bindgen::JsValue;
    use web_sys::console;

    use super::LevelPolicy;

    static POLICY: LevelPolicy =
        LevelPolicy::new(LevelFilter::Info, LevelFilter::Warn);
    static LOGGER: ConsoleLogger = ConsoleLogger;

    struct ConsoleLogger;

    impl Log for ConsoleLogger {
        fn enabled(&self, metadata: &Metadata) -> bool {
            POLICY.allows(metadata.target(), metadata.level())
        }

        fn log(&self, record: &Record) {
            if !self.enabled(record.metadata()) {
                return;
            }
            let line = JsValue::from_str(&format!(
                "[{} {}] {}",
                record.level(),
                record.target(),
                record.args()
            ));
            match record.level() {
                Level::Error => console::error_1(&line),
                Level::Warn => console::warn_1(&line),
                Level::Info => console::info_1(&line),
                Level::Debug | Level::Trace => console::debug_1(&line),
            }
        }

        fn flush(&self) {}
    }

    /// Routes `log` to the browser console with the default levels.
    /// Safe to call twice.
    pub fn install() {
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(POLICY.max());
    }

    /// Changes verbosity
    pub fn set_levels(app: LevelFilter, dependencies: Option<LevelFilter>) {
        POLICY.set(app, dependencies.unwrap_or_else(|| POLICY.gpu()));
        log::set_max_level(POLICY.max());
    }
}

#[cfg(target_arch = "wasm32")]
pub use console::{install, set_levels};

#[cfg(test)]
pub fn init_test() {
    let _ = env_logger::builder().is_test(true).try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_level_names_in_any_case() {
        assert_eq!(parse_level("debug").unwrap(), LevelFilter::Debug);
        assert_eq!(parse_level("  WARN ").unwrap(), LevelFilter::Warn);
        assert_eq!(parse_level("off").unwrap(), LevelFilter::Off);
    }

    #[test]
    fn rejects_unknown_level_names() {
        assert!(matches!(
            parse_level("loud"),
            Err(Error::InvalidLogLevel(_))
        ));
        assert!(matches!(parse_level(""), Err(Error::InvalidLogLevel(_))));
    }

    #[test]
    fn gpu_targets_are_recognised_by_crate_root() {
        for target in [
            "wgpu",
            "wgpu_core::device",
            "wgpu_hal::gles",
            "naga::front::wgsl",
        ] {
            assert!(is_gpu_target(target), "{target}");
        }
        for target in ["osm_map::mesh", "my_wgpu_helper", "naga_like", ""] {
            assert!(!is_gpu_target(target), "{target}");
        }
    }

    #[test]
    fn app_and_gpu_levels_are_independent() {
        let policy = LevelPolicy::new(LevelFilter::Debug, LevelFilter::Warn);
        assert!(policy.allows("osm_map::mesh", Level::Debug));
        assert!(!policy.allows("osm_map::mesh", Level::Trace));
        assert!(policy.allows("wgpu_core::device", Level::Warn));
        assert!(!policy.allows("wgpu_core::device", Level::Info));
    }

    #[test]
    fn off_silences_everything_including_errors() {
        let policy = LevelPolicy::new(LevelFilter::Off, LevelFilter::Off);
        assert!(!policy.allows("osm_map", Level::Error));
        assert!(!policy.allows("wgpu", Level::Error));
    }

    #[test]
    fn max_is_the_more_verbose_side_and_set_updates_it() {
        let policy = LevelPolicy::new(LevelFilter::Info, LevelFilter::Trace);
        assert_eq!(policy.max(), LevelFilter::Trace);
        policy.set(LevelFilter::Error, LevelFilter::Warn);
        assert_eq!(
            (policy.app(), policy.gpu()),
            (LevelFilter::Error, LevelFilter::Warn)
        );
        assert_eq!(policy.max(), LevelFilter::Warn);
    }
}
