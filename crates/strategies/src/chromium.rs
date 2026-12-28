use std::path::Path;

use domain::{IsolationStrategy, LaunchSpec, ProcessInfo};

use crate::paths::{same_folder, same_program};

const FLAG: &str = "--user-data-dir=";

/// Electron and Chromium apps keep everything in the folder given by
/// `--user-data-dir`.
pub struct Chromium;

impl Chromium {
    pub const ID: &'static str = "chromium";
}

impl IsolationStrategy for Chromium {
    fn launch_spec(&self, profile_dir: Option<&Path>) -> LaunchSpec {
        LaunchSpec {
            args: profile_dir
                .map(|dir| format!("{FLAG}{}", dir.display()))
                .into_iter()
                .collect(),
            env: Vec::new(),
        }
    }

    fn owns(&self, process: &ProcessInfo, executable: &Path, profile_dir: Option<&Path>) -> bool {
        // Helper processes (renderer, GPU and so on) carry --type=.
        if !same_program(&process.exe, executable)
            || process.args.iter().any(|a| a.starts_with("--type="))
        {
            return false;
        }
        let used = process.args.iter().find_map(|a| a.strip_prefix(FLAG));
        match (used, profile_dir) {
            (None, None) => true,
            (Some(used), Some(dir)) => same_folder(used, dir),
            _ => false,
        }
    }

    fn can_detect_running(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = r"C:\Program Files\WindowsApps\Claude_1.0.0.0_x64__abc\app\Claude.exe";
    const WORK: &str = r"C:\Users\a b\AppData\Roaming\ClaudeProfiles\1a2b3c4d";

    fn process(args: &[&str]) -> ProcessInfo {
        ProcessInfo {
            pid: 1,
            exe: APP.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    fn owns(args: &[&str], dir: Option<&str>) -> bool {
        Chromium.owns(&process(args), Path::new(APP), dir.map(Path::new))
    }

    #[test]
    fn the_profile_folder_is_passed_as_an_argument() {
        assert_eq!(Chromium.launch_spec(None), LaunchSpec::default());
        assert_eq!(
            Chromium.launch_spec(Some(Path::new(WORK))).args,
            [format!("--user-data-dir={WORK}")]
        );
    }

    #[test]
    fn a_process_belongs_to_exactly_its_profile() {
        let flag = format!("--user-data-dir=\"{}\\\"", WORK.to_uppercase());
        assert!(owns(&["Claude.exe"], None));
        assert!(owns(&["Claude.exe", &flag], Some(WORK)));
        assert!(!owns(&["Claude.exe", &flag], None));
        assert!(!owns(&["Claude.exe"], Some(WORK)));
        assert!(!owns(&["Claude.exe", &flag], Some(r"C:\Temp\1a2b3c4d")));
    }

    #[test]
    fn helpers_are_ignored() {
        assert!(!owns(&["Claude.exe", "--type=renderer"], None));
    }
}
