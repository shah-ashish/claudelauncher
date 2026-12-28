//! What the services need from the outside world.

use std::path::{Path, PathBuf};

use crate::{
    Catalog, LaunchError, LaunchSpec, LaunchTarget, Pid, ProcessInfo, StopError, StoreError,
};

pub trait ProfileRepository {
    fn load(&self) -> Result<Catalog, StoreError>;
    fn save(&self, catalog: &Catalog) -> Result<(), StoreError>;
}

/// Profile data folders. Removal is in two stages so that a folder in use is
/// never partly deleted.
pub trait ProfileDirs {
    /// Renames the folder out of the way and returns its new path, or `None`
    /// if there is no folder.
    fn move_aside(&self, dir: &Path) -> Result<Option<PathBuf>, StoreError>;
    fn restore(&self, moved: &Path, original: &Path) -> Result<(), StoreError>;
    fn delete(&self, moved: &Path) -> Result<(), StoreError>;
}

pub trait ProcessController: Send + Sync {
    /// The executable behind a launch target.
    fn resolve(&self, target: &LaunchTarget) -> Result<PathBuf, LaunchError>;
    fn list(&self) -> Vec<ProcessInfo>;
    fn start(&self, target: &LaunchTarget, spec: &LaunchSpec) -> Result<Pid, LaunchError>;
    fn stop_tree(&self, pid: Pid) -> Result<(), StopError>;
}

/// An app found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub target: LaunchTarget,
}

pub trait InstalledApps: Send + Sync {
    /// Only apps that are installed now.
    fn scan(&self) -> Vec<InstalledApp>;
}
