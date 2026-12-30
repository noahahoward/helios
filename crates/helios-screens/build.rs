//! Makes the screens. Buttons and switches look like those of the system Helios is built for.
fn main() {
    let mac = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "macos");
    let look = slint_build::CompilerConfiguration::new().with_style(if mac { "cupertino" } else { "fluent" }.into());
    slint_build::compile_with_config("ui/app.slint", look).expect("the screens compile");
}
