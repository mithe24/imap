pub mod error;
pub mod geo;
pub mod imdf;
pub mod routing;

#[cfg(test)]
fn init_test() {
    let _ = env_logger::builder().is_test(true).try_init();
}
