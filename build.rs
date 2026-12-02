//! Embed the Windows icon and version resource. Other targets build without resources.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon/hushframe.ico");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = env!("CARGO_PKG_VERSION");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("packaging/icon/hushframe.ico")
            .set("ProductName", "Hushframe")
            .set("FileDescription", "Hushframe media player")
            .set("InternalName", "hushframe")
            .set("OriginalFilename", "hushframe.exe")
            .set("CompanyName", "Hushframe contributors")
            .set(
                "LegalCopyright",
                "Copyright (C) 2026 Hushframe contributors. GPL-3.0-or-later.",
            )
            .set("ProductVersion", version)
            .set("FileVersion", version);
        if let Err(error) = resource.compile() {
            panic!("Windows resources could not be compiled: {error}");
        }
    }
}
