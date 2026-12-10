// Embeds the app icon (and version info) into screentime.exe so Explorer,
// the desktop shortcut and the taskbar show it. If the Windows resource
// compiler is not found, the build still succeeds; only the file icon is
// missing (the running window still gets its icon at runtime).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Screen Time");
        res.set("FileDescription", "Screen Time");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Could not embed the app icon in the .exe ({e}). The app works the same.");
        }
    }
}
