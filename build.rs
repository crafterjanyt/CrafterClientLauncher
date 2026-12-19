// Bettet das Icon und die Versionsinfos in die Windows-EXE ein
// (Explorer, Taskleiste, Task-Manager).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Crafter Launcher");
        res.set("FileDescription", "Crafter Launcher");
        res.set("CompanyName", "Crafter");
        if let Err(e) = res.compile() {
            // Build soll nicht scheitern, nur weil das Icon nicht eingebettet werden konnte.
            println!("cargo:warning=Icon konnte nicht eingebettet werden: {e}");
        }
    }
}
