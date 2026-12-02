use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::EngineError;

const MAX_RECEIPT_BYTES: u64 = 128 * 1024;
pub const MANIFEST: &str = include_str!("../../packaging/mpv-runtime.json");

#[derive(Debug, Deserialize)]
pub struct RuntimeManifest {
    pub schema_version: u32,
    pub target: String,
    pub version: String,
    pub library_file: String,
    pub archive_url: String,
    pub archive_sha256: String,
}

impl RuntimeManifest {
    pub fn pinned() -> Result<Self, EngineError> {
        let manifest: Self = serde_json::from_str(MANIFEST)
            .map_err(|_| EngineError::InvalidManifest("embedded JSON"))?;
        if manifest.schema_version != 1 || !valid_hash(&manifest.archive_sha256) {
            return Err(EngineError::InvalidManifest("embedded schema or checksum"));
        }
        Ok(manifest)
    }
}

#[derive(Debug, Deserialize)]
struct Receipt {
    schema_version: u32,
    target: String,
    archive_sha256: String,
    library_relative_path: PathBuf,
    files: Vec<RuntimeFile>,
}

#[derive(Debug, Deserialize)]
struct RuntimeFile {
    path: PathBuf,
    sha256: String,
    size: u64,
}

/// Only verification can construct a runtime accepted by the native adapter.
pub struct VerifiedRuntime {
    pub(super) library: PathBuf,
}

pub fn verify_runtime(directory: &Path) -> Result<VerifiedRuntime, EngineError> {
    if !directory.is_absolute() {
        return Err(EngineError::InvalidManifest(
            "runtime directory must be absolute",
        ));
    }
    let manifest = RuntimeManifest::pinned()?;
    let receipt_path = directory.join("acquisition.json");
    let file = File::open(&receipt_path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            EngineError::RuntimeMissing
        } else {
            EngineError::RuntimeIo(error)
        }
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_RECEIPT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(EngineError::RuntimeIo)?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(EngineError::InvalidManifest("receipt exceeds 128 KiB"));
    }
    let receipt: Receipt =
        serde_json::from_slice(&bytes).map_err(|_| EngineError::InvalidManifest("receipt JSON"))?;
    validate_receipt(&manifest, &receipt)?;
    let root = fs::canonicalize(directory).map_err(EngineError::RuntimeIo)?;
    for entry in &receipt.files {
        let path = contained_file(&root, &entry.path)?;
        let mut file = File::open(path).map_err(EngineError::RuntimeIo)?;
        if file.metadata().map_err(EngineError::RuntimeIo)?.len() != entry.size {
            return Err(EngineError::Integrity);
        }
        let mut hash = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let count = file.read(&mut buffer).map_err(EngineError::RuntimeIo)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        if format!("{:x}", hash.finalize()) != entry.sha256 {
            return Err(EngineError::Integrity);
        }
    }
    let library = contained_file(&root, &receipt.library_relative_path)?;
    Ok(VerifiedRuntime { library })
}

fn contained_file(root: &Path, relative: &Path) -> Result<PathBuf, EngineError> {
    validate_relative_path(relative)?;
    let path = fs::canonicalize(root.join(relative)).map_err(EngineError::RuntimeIo)?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(EngineError::InvalidManifest(
            "component escapes runtime directory",
        ));
    }
    Ok(path)
}

fn validate_relative_path(path: &Path) -> Result<(), EngineError> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path
            .as_os_str()
            .to_str()
            .is_none_or(|value| value.contains(':') || value.contains('\\'))
    {
        // Receipts use slash-separated relative paths on every platform. Reject NT prefixes,
        // alternate data streams and backslash traversal even when tested on Unix.
        return Err(EngineError::InvalidManifest(
            "invalid relative component path",
        ));
    }
    Ok(())
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn validate_receipt(manifest: &RuntimeManifest, receipt: &Receipt) -> Result<(), EngineError> {
    if receipt.schema_version != 1
        || receipt.target != manifest.target
        || receipt.archive_sha256 != manifest.archive_sha256
    {
        return Err(EngineError::InvalidManifest(
            "receipt does not match pinned archive",
        ));
    }
    validate_relative_path(&receipt.library_relative_path)?;
    if receipt.library_relative_path.file_name()
        != Some(std::ffi::OsStr::new(&manifest.library_file))
    {
        return Err(EngineError::InvalidManifest("unexpected library filename"));
    }
    if receipt.files.is_empty() || receipt.files.len() > 128 {
        return Err(EngineError::InvalidManifest("invalid DLL count"));
    }
    let mut names = HashSet::new();
    for entry in &receipt.files {
        validate_relative_path(&entry.path)?;
        if !valid_hash(&entry.sha256) || !names.insert(&entry.path) {
            return Err(EngineError::InvalidManifest(
                "invalid checksum or duplicate file",
            ));
        }
    }
    if !names.contains(&receipt.library_relative_path) {
        return Err(EngineError::InvalidManifest(
            "main library is not inventoried",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "mediaplayer-runtime-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir(&directory).unwrap();
            Self(directory)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            // Only this test's freshly created temporary directory is removed.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn receipt(manifest: &RuntimeManifest) -> Receipt {
        Receipt {
            schema_version: 1,
            target: manifest.target.clone(),
            archive_sha256: manifest.archive_sha256.clone(),
            library_relative_path: manifest.library_file.clone().into(),
            files: vec![RuntimeFile {
                path: manifest.library_file.clone().into(),
                sha256: "a".repeat(64),
                size: 1,
            }],
        }
    }

    #[test]
    fn rejects_traversal_absolute_paths_and_windows_streams() {
        for path in [
            "",
            "../engine.dll",
            "/engine.dll",
            "C:/engine.dll",
            "a/../../engine.dll",
            "a\\..\\engine.dll",
            "engine.dll:stream",
        ] {
            assert!(validate_relative_path(Path::new(path)).is_err(), "{path}");
        }
        assert!(validate_relative_path(Path::new("bin/libmpv-2.dll")).is_ok());
    }

    #[test]
    fn rejects_wrong_archive_missing_main_and_duplicate_entries() {
        let manifest = RuntimeManifest::pinned().unwrap();
        let mut value = receipt(&manifest);
        assert!(validate_receipt(&manifest, &value).is_ok());
        value.archive_sha256 = "0".repeat(64);
        assert!(validate_receipt(&manifest, &value).is_err());
        value = receipt(&manifest);
        value.files[0].path = "other.dll".into();
        assert!(validate_receipt(&manifest, &value).is_err());
        value = receipt(&manifest);
        value.files.push(RuntimeFile {
            path: manifest.library_file.clone().into(),
            sha256: "b".repeat(64),
            size: 2,
        });
        assert!(validate_receipt(&manifest, &value).is_err());
    }

    #[test]
    fn detects_component_changes_before_native_loading() {
        let fixture = Fixture::new();
        let manifest = RuntimeManifest::pinned().unwrap();
        let contents = b"test-only component";
        let receipt = serde_json::json!({
            "schema_version": 1, "target": manifest.target,
            "archive_sha256": manifest.archive_sha256,
            "library_relative_path": manifest.library_file,
            "files": [{ "path": manifest.library_file,
                "sha256": format!("{:x}", Sha256::digest(contents)), "size": contents.len() }]
        });
        fs::write(
            fixture.0.join("acquisition.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        let library = fixture.0.join(&manifest.library_file);
        fs::write(&library, contents).unwrap();
        assert!(verify_runtime(&fixture.0).is_ok());
        let mut changed = contents.to_vec();
        changed[0] = b'X';
        fs::write(library, changed).unwrap();
        assert!(matches!(
            verify_runtime(&fixture.0),
            Err(EngineError::Integrity)
        ));
    }
}
