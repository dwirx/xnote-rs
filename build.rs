//! Embeds the original XNote icon and version info into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/xnote.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/xnote.ico")
            .set("ProductName", "XNote")
            .set(
                "FileDescription",
                "XNote - Fast and Lightweight Text Editor",
            )
            .set("CompanyName", "XNote")
            .set("LegalCopyright", "MIT License")
            .set("OriginalFilename", "xnote.exe")
            .set("InternalName", "xnote");
        if let Err(e) = res.compile() {
            // A missing resource compiler must not break the build; the exe just has no icon.
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}
