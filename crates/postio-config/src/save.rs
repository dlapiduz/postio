//! A contract with `watch`: the watcher sees a create-or-modify of a scratch file followed by a
//! rename, so an in-place write would be invisible to the running app. Both frontends save through
//! here.

use std::io::Write;
use std::path::Path;

fn staged(path: &Path, text: &str) -> std::io::Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(text.as_bytes())?;
    Ok(file)
}

/// Replaces the contents in one rename, following an existing config symlink.
pub fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let target = if path.is_symlink() {
        path.canonicalize()?
    } else {
        path.to_owned()
    };
    staged(&target, text)?.persist(&target)?;
    Ok(())
}

pub(crate) fn seed(path: &Path, text: &str) -> std::io::Result<bool> {
    match staged(path, text)?.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_does_not_clobber_a_neighboring_scratch_file() {
        let folder = tempfile::tempdir().expect("config folder");
        let dir = folder.path();
        let path = dir.join("config.toml");
        let other = dir.join(".config.toml.tmp");
        std::fs::write(&other, "in progress").expect("another save");
        write_atomically(&path, "[ui]\n").expect("save");
        assert_eq!(std::fs::read_to_string(&path).expect("new file"), "[ui]\n");
        assert_eq!(
            std::fs::read_to_string(&other).expect("other file"),
            "in progress"
        );
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_link_keeps_the_managed_config_in_place() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().expect("config folder");
        let dir = folder.path();
        let target = dir.join("managed.toml");
        let path = dir.join("config.toml");
        std::fs::write(&target, "# original\n").expect("managed file");
        symlink("managed.toml", &path).expect("link");
        write_atomically(&path, "[ui]\n").expect("save");
        assert!(path.is_symlink());
        assert_eq!(
            std::fs::read_to_string(&target).expect("managed file"),
            "[ui]\n"
        );
        assert_eq!(
            target.metadata().expect("mode").permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn write_atomically_replaces_the_file_and_cleans_up_the_scratch_file() {
        let dir = std::env::temp_dir().join(format!(
            "postio-settings-write-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        write_atomically(&path, "[ui]\ndensity = \"compact\"\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[ui]\ndensity = \"compact\"\n"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name() != "config.toml")
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        write_atomically(&path, "[ui]\ndensity = \"comfortable\"\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[ui]\ndensity = \"comfortable\"\n"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_atomically_creates_missing_parent_directories() {
        let dir = std::env::temp_dir().join(format!(
            "postio-settings-write-parent-{}-{}",
            std::process::id(),
            line!()
        ));
        let path = dir.join("nested").join("config.toml");

        write_atomically(&path, "[ui]\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[ui]\n");

        std::fs::remove_dir_all(&dir).ok();
    }
}
