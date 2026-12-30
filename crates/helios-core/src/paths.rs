//! Where Helios keeps its things.
use crate::{id::TaskId, tunables};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// `HELIOS_SUPPORT` moves everything, for lab runs and tests. Only debug builds listen to it.
pub fn support() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(folder) = env::var_os("HELIOS_SUPPORT") {
        return folder.into();
    }
    if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("Helios")
    } else {
        env::home_dir().unwrap_or_else(env::temp_dir).join("Library/Application Support/Helios")
    }
}

pub fn models() -> PathBuf {
    support().join("Models")
}

pub fn logs() -> PathBuf {
    support().join("logs")
}

pub fn artifacts(task: &TaskId) -> PathBuf {
    support().join("Artifacts").join(task.as_str())
}

/// Keys, cage rules and one folder per engine.
pub fn run() -> PathBuf {
    run_folder(&support(), &env::temp_dir())
}

/// The socket of an engine. It lies in the only folder that engine may write to.
pub fn socket(run: &Path, role: &str) -> PathBuf {
    run.join(role).join("engine.sock")
}

/// A Unix socket's path has to be short. With a very long home folder everything moves to the temporary folder.
fn run_folder(support: &Path, temporary: &Path) -> PathBuf {
    let usual = support.join("run");
    if socket(&usual, "helper").as_os_str().len() <= tunables::SOCKET_PATH_BYTES { usual } else { temporary.join("helios-run") }
}

/// A folder only this user can look into.
pub fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support(user: &str) -> PathBuf {
        format!("/Users/{user}/Library/Application Support/Helios").into()
    }

    /// macOS allows user names of 32 characters.
    #[test]
    fn socket_path_fits() {
        let run = run_folder(&support(&"x".repeat(32)), Path::new("/private/var/folders/mp/kvtj71z54psbpn4p942m3zd40000gn/T"));
        assert!(run.starts_with("/Users/") && socket(&run, "helper").as_os_str().len() <= 103);
    }

    #[test]
    fn a_very_long_home_folder_uses_the_temporary_folder() {
        let temporary = Path::new("/private/var/folders/mp/kvtj71z54psbpn4p942m3zd40000gn/T");
        let run = run_folder(&support(&"ü".repeat(40)), temporary);
        assert!(run.starts_with(temporary) && socket(&run, "helper").as_os_str().len() <= 103);
    }

    #[test]
    fn every_engine_has_a_folder_of_its_own() {
        assert_eq!(socket(Path::new("/r"), "main"), Path::new("/r/main/engine.sock"));
        assert_eq!(socket(Path::new("/r"), "helper"), Path::new("/r/helper/engine.sock"));
    }
}
