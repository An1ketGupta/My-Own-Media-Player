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

const FOLDER: &str = "Velour";
/// The app's name before 0.1.0-alpha.2, still used by data saved then.
const EARLIER_FOLDER: &str = "Hushframe";

/// The app's folder inside `base`. With `adopt`, a folder saved under the earlier name is renamed
/// first, in one step. While that is not possible, such as when the earlier app is open, the
/// earlier folder stays in use, so saved data is never split or left behind.
fn app_folder(base: &Path, adopt: bool) -> PathBuf {
    let (current, earlier) = (base.join(FOLDER), base.join(EARLIER_FOLDER));
    if current.exists() || !earlier.exists() {
        return current;
    }
    // Another launch may have renamed it in the meantime.
    if adopt && (std::fs::rename(&earlier, &current).is_ok() || current.exists()) {
        return current;
    }
    earlier
}

impl AppPaths {
    /// `adopt` allows moving data saved under the app's earlier name; see `app_folder`.
    pub fn resolve(adopt: bool) -> Result<Self, PathError> {
        let base = BaseDirs::new().ok_or(PathError::AppDataUnavailable)?;
        Ok(Self::inside(
            base.data_local_dir(),
            base.config_dir(),
            adopt,
        ))
    }
    fn inside(local: &Path, roaming: &Path, adopt: bool) -> Self {
        let data = app_folder(local, adopt);
        // The database shows whether the earlier app is open; its settings move only after it.
        let settings = app_folder(roaming, adopt && data.ends_with(FOLDER));
        Self {
            preferences: settings.join("settings.toml"),
            database: data.join("player.sqlite3"),
            logs: data.join("logs"),
        }
    }
}

/// Where snapshots are saved: a Velour folder inside the person's Pictures folder.
pub fn snapshot_directory() -> Option<PathBuf> {
    Some(UserDirs::new()?.picture_dir()?.join("Velour"))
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

    /// A local and a roaming base folder with data saved under the earlier name.
    fn earlier_data(test: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("velour-{test}-{}", std::process::id()));
        let (local, roaming) = (root.join("Local"), root.join("Roaming"));
        for (folder, file) in [
            (local.join("Hushframe"), "player.sqlite3"),
            (local.join("Hushframe/Subtitles"), "one.srt"),
            (roaming.join("Hushframe"), "settings.toml"),
        ] {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(file), file).unwrap();
        }
        (root, local, roaming)
    }

    #[test]
    fn data_saved_under_the_earlier_name_moves_once() {
        let (root, local, roaming) = earlier_data("adopt");
        // Developer runs use it where it is.
        let paths = AppPaths::inside(&local, &roaming, false);
        assert!(paths.database.starts_with(local.join("Hushframe")) && paths.database.exists());
        assert!(paths.preferences.starts_with(roaming.join("Hushframe")));

        let paths = AppPaths::inside(&local, &roaming, true);
        assert_eq!(paths.database, local.join("Velour").join("player.sqlite3"));
        assert_eq!(
            std::fs::read(&paths.database).unwrap(),
            b"player.sqlite3".as_slice()
        );
        assert!(local.join("Velour/Subtitles/one.srt").exists());
        assert!(
            paths.preferences.starts_with(roaming.join("Velour")) && paths.preferences.exists()
        );
        assert!(!local.join("Hushframe").exists() && !roaming.join("Hushframe").exists());

        // The earlier app, started again, makes a new folder. It never replaces the current one.
        std::fs::create_dir_all(local.join("Hushframe")).unwrap();
        std::fs::write(local.join("Hushframe/player.sqlite3"), "later").unwrap();
        let paths = AppPaths::inside(&local, &roaming, true);
        assert_eq!(
            std::fs::read(&paths.database).unwrap(),
            b"player.sqlite3".as_slice()
        );
        assert!(local.join("Hushframe/player.sqlite3").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn data_in_use_by_the_earlier_app_stays_until_it_closes() {
        let (root, local, roaming) = earlier_data("busy");
        let database = local.join("Hushframe/player.sqlite3");
        std::fs::remove_file(&database).unwrap();
        let open = rusqlite::Connection::open(&database).unwrap();
        open.execute_batch("CREATE TABLE kept (value TEXT)")
            .unwrap();

        let paths = AppPaths::inside(&local, &roaming, true);
        assert_eq!(
            paths.database,
            local.join("Hushframe").join("player.sqlite3")
        );
        assert!(paths.preferences.starts_with(roaming.join("Hushframe")));
        assert!(paths.database.exists() && paths.preferences.exists());
        assert!(!local.join("Velour").exists() && !roaming.join("Velour").exists());
        open.execute_batch("INSERT INTO kept VALUES ('x')").unwrap();
        drop(open);

        // An open log has the same effect.
        std::fs::create_dir_all(local.join("Hushframe/logs")).unwrap();
        let log = std::fs::File::create(local.join("Hushframe/logs/player.log")).unwrap();
        assert!(
            AppPaths::inside(&local, &roaming, true)
                .logs
                .starts_with(local.join("Hushframe"))
        );
        drop(log);

        let paths = AppPaths::inside(&local, &roaming, true);
        assert!(paths.database.starts_with(local.join("Velour")) && paths.database.exists());
        assert!(
            paths.preferences.starts_with(roaming.join("Velour")) && paths.preferences.exists()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_first_launch_uses_the_current_name() {
        let root = std::env::temp_dir().join(format!("velour-first-{}", std::process::id()));
        let paths = AppPaths::inside(&root.join("Local"), &root.join("Roaming"), true);
        assert!(paths.logs.starts_with(root.join("Local").join("Velour")));
        assert!(
            paths
                .preferences
                .starts_with(root.join("Roaming").join("Velour"))
        );
        assert!(!root.exists());
    }

    #[test]
    fn runtime_override_never_implicitly_searches_the_working_directory() {
        assert!(matches!(
            runtime_directory(Some(Path::new("runtime/mpv"))),
            Err(PathError::RelativeRuntime)
        ));
        let absolute = std::env::temp_dir().join("Velour-test-runtime");
        assert_eq!(runtime_directory(Some(&absolute)).unwrap(), absolute);
    }
}
