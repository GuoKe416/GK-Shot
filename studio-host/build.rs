fn main() {
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../assets/gk-shot.ico")
        .set("ProductName", "GK-Shot Studio")
        .set("FileDescription", "GK-Shot Studio")
        .set("CompanyName", "GuoKe");
    r.compile().unwrap();
}
