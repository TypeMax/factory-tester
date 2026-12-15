// Puts the icon and version info into the Windows exe (Explorer, taskbar
// pin, shortcuts). Nothing to do on other systems.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "TypeMax Factory Tester")
            .set("FileDescription", "TypeMax factory key test")
            .set("CompanyName", "TypeMax");
        res.compile().expect("Windows resources");
    }
}
