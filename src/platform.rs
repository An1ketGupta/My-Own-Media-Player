//! Resolve paths once at startup, never from the current working directory while painting.
use std::path::{Path, PathBuf};

use directories::{BaseDirs, UserDirs};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PathError {
    #[error("Your application-data directories could not be located.")]
    AppDataUnavailable,
    #[error("The application's installation directory could not be located.")]
    ExecutableUnavailable(#[source] std::io::Error),
    #[error("The runtime directory must be an absolute path.")]
    RelativeRuntime,
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub preferences: PathBuf,
    pub database: PathBuf,
    pub logs: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, PathError> {
        let base = BaseDirs::new().ok_or(PathError::AppDataUnavailable)?;
        Ok(Self {
            preferences: base.config_dir().join("Hushframe/settings.toml"),
            database: base.data_local_dir().join("Hushframe/player.sqlite3"),
            logs: base.data_local_dir().join("Hushframe/logs"),
        })
    }
}

/// Where snapshots are saved: a Hushframe folder inside the person's Pictures folder.
pub fn snapshot_directory() -> Option<PathBuf> {
    Some(UserDirs::new()?.picture_dir()?.join("Hushframe"))
}

/// Packages put the private runtime beside the executable. Development uses an explicit override.
pub fn runtime_directory(override_path: Option<&Path>) -> Result<PathBuf, PathError> {
    if let Some(path) = override_path {
        if !path.is_absolute() {
            return Err(PathError::RelativeRuntime);
        }
        return Ok(path.to_path_buf());
    }
    let executable = std::env::current_exe().map_err(PathError::ExecutableUnavailable)?;
    let parent = executable.parent().ok_or_else(|| {
        PathError::ExecutableUnavailable(std::io::Error::other("Executable has no parent"))
    })?;
    Ok(parent.join("runtime/mpv"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_override_never_implicitly_searches_the_working_directory() {
        assert!(matches!(
            runtime_directory(Some(Path::new("runtime/mpv"))),
            Err(PathError::RelativeRuntime)
        ));
        let absolute = std::env::temp_dir().join("Hushframe-test-runtime");
        assert_eq!(runtime_directory(Some(&absolute)).unwrap(), absolute);
    }
}
