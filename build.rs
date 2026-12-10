//! Gives the Windows program its icon (packaging/icons/visualcraft.ico), which Explorer, the
//! taskbar and shortcuts show. Other systems take the icon from the files in packaging/.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icons/visualcraft.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icons/visualcraft.ico");
        // A missing resource compiler costs the icon, not the build.
        if let Err(e) = res.compile() {
            println!("cargo:warning=The program icon wasn't embedded: {e}");
        }
    }
}
