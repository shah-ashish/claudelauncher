use std::path::{Path, PathBuf};

pub type Pid = u32;

/// Arguments and environment variables that select a profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSpec {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: Pid,
    pub exe: PathBuf,
    pub args: Vec<String>,
}

/// One way of keeping an app's profiles apart. `None` as the profile folder
/// means the app's normal profile.
pub trait IsolationStrategy: Send + Sync {
    fn launch_spec(&self, profile_dir: Option<&Path>) -> LaunchSpec;

    /// Whether this is the main process of that profile of the app at
    /// `executable`.
    fn owns(&self, process: &ProcessInfo, executable: &Path, profile_dir: Option<&Path>) -> bool;

    /// False if a running profile cannot be recognised from its process.
    fn can_detect_running(&self) -> bool;
}
