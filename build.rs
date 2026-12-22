fn main() {
    println!("cargo:rerun-if-changed=assets/gk-shot.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/gk-shot.ico");
        resource.set("ProductName", "GK-Shot");
        resource.set("FileDescription", "GK-Shot — Capture & Studio");
        resource.set("CompanyName", "GuoKe");
        resource.set("LegalCopyright", "Copyright © 2026 GuoKe");
        resource.set("OriginalFilename", "GK-Shot.exe");
        resource.compile().expect("compile Windows application icon");
    }
}
