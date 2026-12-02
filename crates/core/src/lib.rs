pub mod error;
pub mod geo;
pub mod imdf;
pub mod routing;

#[cfg(test)]
fn init_test() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}
