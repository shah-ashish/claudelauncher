use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use domain::{ProfileDirs, StoreError};

const MARK: &str = ".removing";

/// Profile folders on the local disk.
pub struct FsProfileDirs;

impl ProfileDirs for FsProfileDirs {
    fn move_aside(&self, dir: &Path) -> Result<Option<PathBuf>, StoreError> {
        if !dir.exists() {
            return Ok(None);
        }
        let name = dir
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or_else(|| StoreError(format!("Invalid folder: {}", dir.display())))?;
        // A folder left over from an earlier removal keeps its name.
        let target = (1..100)
            .map(|n| dir.with_file_name(format!("{name}{MARK}-{n}")))
            .find(|path| !path.exists())
            .ok_or_else(|| StoreError("Too many folders are waiting to be removed.".into()))?;
        // Windows refuses to rename a folder while a file inside it is open,
        // and a process that was just stopped can take a moment to let go.
        for _ in 0..10 {
            if fs::rename(dir, &target).is_ok() {
                return Ok(Some(target));
            }
            thread::sleep(Duration::from_millis(200));
        }
        fs::rename(dir, &target)
            .map(|()| Some(target))
            .map_err(|e| StoreError(format!("The profile folder is in use: {e}")))
    }

    fn restore(&self, moved: &Path, original: &Path) -> Result<(), StoreError> {
        if original.exists() {
            return Err(StoreError(format!(
                "Could not restore {}: {} already exists.",
                moved.display(),
                original.display()
            )));
        }
        fs::rename(moved, original)
            .map_err(|e| StoreError(format!("Could not restore {}: {e}", moved.display())))
    }

    fn delete(&self, moved: &Path) -> Result<(), StoreError> {
        if !was_moved_aside(moved) {
            return Err(StoreError(format!(
                "Not deleting {}: it was not moved aside for removal.",
                moved.display()
            )));
        }
        fs::remove_dir_all(moved)
            .map_err(|e| StoreError(format!("Some files remain in {}: {e}", moved.display())))
    }
}

fn was_moved_aside(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .and_then(|name| name.rsplit_once(MARK))
        .and_then(|(_, rest)| rest.strip_prefix('-'))
        .is_some_and(|n| n.parse::<u32>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn a_folder_can_be_moved_aside_restored_and_deleted() {
        let dir = TestDir::new();
        let profile = dir.path().join("abc");
        fs::create_dir(&profile).unwrap();
        fs::write(profile.join("cookie"), "1").unwrap();

        let moved = FsProfileDirs.move_aside(&profile).unwrap().unwrap();
        assert!(!profile.exists());
        FsProfileDirs.restore(&moved, &profile).unwrap();
        assert!(profile.join("cookie").exists());

        let moved = FsProfileDirs.move_aside(&profile).unwrap().unwrap();
        FsProfileDirs.delete(&moved).unwrap();
        assert!(!moved.exists());
        assert_eq!(FsProfileDirs.move_aside(&profile).unwrap(), None);
    }

    #[test]
    fn other_folders_are_never_deleted() {
        let dir = TestDir::new();
        assert!(FsProfileDirs.delete(dir.path()).is_err());
        assert!(dir.path().exists());
    }
}
