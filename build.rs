fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/payback2.ico")
            .set("ProductName", "Payback Collection")
            .set("FileDescription", "Payback Collection launcher")
            .set("OriginalFilename", "Payback 2.exe")
            .compile()
            .expect("Windows application icon should compile");
    }
}
