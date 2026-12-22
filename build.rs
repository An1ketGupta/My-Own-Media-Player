//! Embed the Windows icon and version resource. Other targets build without resources.

fn main() {
    println!("cargo:rerun-if-changed=packaging/icon/hushframe.ico");
    println!("cargo:rerun-if-changed=build.rs");
    // Watch the folder: a missing file listed here would rebuild the app every time.
    println!("cargo:rerun-if-changed=packaging");
    subtitle_key();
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

/// Build in the project's OpenSubtitles key when its file exists. Without one the app leaves
/// online subtitles out. The file is not committed, so other builds need a key of their own.
fn subtitle_key() {
    let Ok(text) = std::fs::read_to_string("packaging/opensubtitles-key.txt") else {
        return;
    };
    let key = text.trim_start_matches('\u{feff}').trim();
    if key.is_empty() || key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        panic!("packaging/opensubtitles-key.txt must hold one key and nothing else");
    }
    println!("cargo:rustc-env=HUSHFRAME_OPENSUBTITLES_KEY={key}");
}
