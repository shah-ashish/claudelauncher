use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, MutexGuard, PoisonError},
};

use domain::{
    LaunchError, LaunchSpec, LaunchTarget, Pid, ProcessController, ProcessInfo, StopError,
};
use sysinfo::System;

use crate::{
    packages::{self, Package},
    processes,
};

/// Starts, finds and stops apps on this computer.
pub struct WindowsProcesses {
    system: Mutex<System>,
    packages: Mutex<HashMap<String, Package>>,
}

impl Default for WindowsProcesses {
    fn default() -> Self {
        Self {
            system: Mutex::new(System::new()),
            packages: Mutex::default(),
        }
    }
}

impl WindowsProcesses {
    pub fn new() -> Self {
        Self::default()
    }

    fn package(&self, name: &str) -> Result<Package, LaunchError> {
        let package = packages::find(name)?;
        lock(&self.packages).insert(name.to_owned(), package.clone());
        Ok(package)
    }
}

/// A panic in another thread does not spoil these caches.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ProcessController for WindowsProcesses {
    fn resolve(&self, target: &LaunchTarget) -> Result<PathBuf, LaunchError> {
        match target {
            LaunchTarget::Executable(path) => existing(path),
            LaunchTarget::StorePackage(name) => {
                let cached = lock(&self.packages).get(name).cloned();
                match cached {
                    Some(package) if package.executable.is_file() => Ok(package.executable),
                    _ => Ok(self.package(name)?.executable),
                }
            }
        }
    }

    fn list(&self) -> Vec<ProcessInfo> {
        processes::list(&mut lock(&self.system))
    }

    fn start(&self, target: &LaunchTarget, spec: &LaunchSpec) -> Result<Pid, LaunchError> {
        let mut command = match target {
            LaunchTarget::Executable(path) => Command::new(existing(path)?),
            LaunchTarget::StorePackage(name) => {
                let package = self.package(name)?;
                if *spec == LaunchSpec::default() {
                    // Open it the way the Start menu does.
                    let mut command = Command::new("explorer.exe");
                    command.arg(format!(
                        "shell:AppsFolder\\{}!{}",
                        package.family, package.app_id
                    ));
                    command
                } else {
                    Command::new(package.executable)
                }
            }
        };
        command
            .args(&spec.args)
            .envs(spec.env.iter().map(|(key, value)| (key, value)))
            .spawn()
            .map(|child| child.id())
            .map_err(|e| LaunchError(format!("Could not open the app: {e}")))
    }

    fn stop_tree(&self, pid: Pid) -> Result<(), StopError> {
        processes::stop_tree(&mut lock(&self.system), pid)
    }
}

fn existing(path: &Path) -> Result<PathBuf, LaunchError> {
    if path.is_file() {
        Ok(path.to_owned())
    } else {
        Err(LaunchError(format!("Not found: {}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_an_error() {
        let target = LaunchTarget::Executable("no-such-program.exe".into());
        let processes = WindowsProcesses::new();
        assert!(processes.resolve(&target).is_err());
        assert!(processes.start(&target, &LaunchSpec::default()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_started_process_is_listed_and_stopped() {
        let root = std::env::var("SystemRoot").unwrap();
        let ping = LaunchTarget::Executable(Path::new(&root).join("System32").join("PING.EXE"));
        let spec = LaunchSpec {
            args: ["-n", "60", "127.0.0.1"].map(String::from).to_vec(),
            env: Vec::new(),
        };
        let processes = WindowsProcesses::new();
        let pid = processes.start(&ping, &spec).unwrap();
        let found = processes.list().into_iter().find(|p| p.pid == pid).unwrap();
        assert!(found.args.iter().any(|a| a == "127.0.0.1"));
        processes.stop_tree(pid).unwrap();
        assert!(processes.list().iter().all(|p| p.pid != pid));
        // Stopping something that has already gone is fine.
        processes.stop_tree(pid).unwrap();
    }
}
