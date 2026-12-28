use std::{process::Command, thread, time::Duration};

use domain::{Pid, ProcessInfo, StopError};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// A command that does not flash a console window.
pub fn hidden_command(program: &str) -> Command {
    // Only the Windows branch below changes the command.
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn list(system: &mut System) -> Vec<ProcessInfo> {
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet),
    );
    system
        .processes()
        .iter()
        .filter_map(|(pid, process)| {
            Some(ProcessInfo {
                pid: pid.as_u32(),
                exe: process.exe()?.to_owned(),
                args: process
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect(),
            })
        })
        .collect()
}

/// Ends a process and everything it started, and waits until it is gone.
pub fn stop_tree(pid: Pid) -> Result<(), StopError> {
    if !is_alive(pid) {
        return Ok(());
    }
    let output = hidden_command("taskkill.exe")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .output()
        .map_err(|e| StopError(e.to_string()))?;
    // taskkill can report a helper that had already exited, so go by what is left.
    for _ in 0..10 {
        if !is_alive(pid) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(StopError(if message.is_empty() {
        "It is still running.".into()
    } else {
        message
    }))
}

fn is_alive(pid: Pid) -> bool {
    // A new snapshot each time: sysinfo keeps exited processes in an old one
    // when it is asked about single IDs.
    let mut system = System::new();
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), ProcessRefreshKind::new());
    system.process(pid).is_some()
}
