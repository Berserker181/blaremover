//! Gives the Windows programs their icon, and the name that Windows shows for them.

fn main() {
    println!("cargo:rerun-if-changed=data/logo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("data/logo.ico")
            .set("ProductName", "Chat Rule Checker")
            .set("FileDescription", "Chat Rule Checker");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=The program gets no icon: {error}");
        }
    }
}
