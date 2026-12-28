#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{
    Animation, AnimationExt, App, AppContext, Bounds, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, TaskExt,
    Window, WindowBounds, WindowOptions, deferred, div, hsla, px, rgb, size,
};
use gpui_component::{
    Root, Sizable,
    input::{Input, InputEvent, InputState},
};
use gpui_platform::application;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::Write,
    path::{Component, Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use uuid::Uuid;

const INK: u32 = 0xF1F1F6;
const MUTED: u32 = 0xA5A7B8;
const SURFACE: u32 = 0x1A1B23;
const SURFACE_ALT: u32 = 0x24252E;
const BORDER: u32 = 0x2C2E3A;
const CANVAS: u32 = 0x0F1015;
const ACCENT: u32 = 0x4F4AC9;
const ACCENT_DIM: u32 = 0x2B2A55;
const ACCENT_TEXT: u32 = 0xD6D4FF;
const ACCENT_BORDER: u32 = 0x8581E0;
const DANGER: u32 = 0xB3261E;
const DANGER_TEXT: u32 = 0xFF8A80;
const RUNNING: u32 = 0x3FCB8F;
const RUNNING_DIM: u32 = 0x17382E;

/// How often to check which profiles are open.
const SCAN_EVERY: Duration = Duration::from_secs(3);

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    email: String,
    folder: String,
    /// Seconds since 1970 when this profile was last opened from the launcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_used: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum DialogMode {
    Add,
    Rename(usize),
    Remove(usize),
    /// Card index; 0 is the main account.
    Quit(usize),
}

struct AccountsApp {
    profiles: Vec<Profile>,
    dialog: Option<DialogMode>,
    input: Option<Entity<InputState>>,
    input_events: Option<Subscription>,
    /// Folders of profiles being launched; the main account is "".
    opening: HashSet<String>,
    /// Process IDs of each open Claude, by profile folder; "" is the main account.
    running: HashMap<String, Vec<u32>>,
    quitting: HashSet<String>,
    /// The main account is not in accounts.json, so its time is kept apart.
    main_last_used: Option<u64>,
    search: Entity<InputState>,
    menu: Option<usize>,
    message: Option<String>,
    storage_error: Option<String>,
    sessions: HashMap<String, Vec<Child>>,
    root: PathBuf,
}

impl AccountsApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_default())
            .join("ClaudeProfiles");
        let _ = fs::create_dir_all(&root);
        let store = root.join("accounts.json");
        let (profiles, storage_error) = match fs::read_to_string(&store) {
            Ok(text) => {
                // Windows PowerShell's Set-Content -Encoding UTF8 writes a BOM.
                let json = text.strip_prefix('\u{feff}').unwrap_or(&text);
                match serde_json::from_str::<serde_json::Value>(json) {
                    Ok(serde_json::Value::Array(items)) => {
                        match serde_json::from_value::<Vec<Profile>>(serde_json::Value::Array(
                            items,
                        )) {
                            Ok(profiles) => (profiles, None),
                            Err(error) => (
                                Vec::new(),
                                Some(format!("Could not read saved profiles: {error}")),
                            ),
                        }
                    }
                    Ok(value @ serde_json::Value::Object(_)) => {
                        match serde_json::from_value::<Profile>(value) {
                            Ok(profile) => (vec![profile], None),
                            Err(error) => (
                                Vec::new(),
                                Some(format!("Could not read saved profiles: {error}")),
                            ),
                        }
                    }
                    Ok(_) => (
                        Vec::new(),
                        Some("Saved profile data has an unexpected format.".into()),
                    ),
                    Err(error) => (
                        Vec::new(),
                        Some(format!("Could not read saved profiles: {error}")),
                    ),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Vec::new(), None),
            Err(error) => (
                Vec::new(),
                Some(format!("Could not read saved profiles: {error}")),
            ),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search profiles"));
        // Redraw as the user types, so filtering is immediate.
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let main_last_used = fs::read_to_string(root.join("main_last_used"))
            .ok()
            .and_then(|text| text.trim().parse().ok());
        watch_running(cx);
        Self {
            running: HashMap::new(),
            quitting: HashSet::new(),
            main_last_used,
            profiles,
            dialog: None,
            input: None,
            input_events: None,
            opening: HashSet::new(),
            search,
            menu: None,
            message: storage_error.clone(),
            storage_error,
            sessions: HashMap::new(),
            root,
        }
    }

    fn persist(&self) -> Result<(), String> {
        if let Some(error) = &self.storage_error {
            return Err(format!(
                "Saved profiles were not changed because the existing file could not be read: {error}"
            ));
        }
        let path = self.root.join("accounts.json");
        let json = serde_json::to_string_pretty(&self.profiles).map_err(|e| e.to_string())?;
        if path.exists() {
            fs::copy(&path, self.root.join("accounts.json.bak"))
                .map_err(|e| format!("Could not back up saved profiles: {e}"))?;
        }
        // Write a temporary file first, then swap it in, so a crash cannot
        // leave a half-written profile list behind.
        let temp = self.root.join("accounts.json.tmp");
        let mut file = fs::File::create(&temp).map_err(|e| e.to_string())?;
        file.write_all(json.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(temp, path).map_err(|e| e.to_string())
    }

    fn begin_text_dialog(&mut self, mode: DialogMode, window: &mut Window, cx: &mut Context<Self>) {
        let initial = match mode {
            DialogMode::Rename(index) => self
                .profiles
                .get(index)
                .map(|p| p.email.as_str())
                .unwrap_or(""),
            _ => "",
        };
        let initial = initial.to_owned();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Profile name or email")
                .default_value(initial)
        });
        self.input_events = Some(cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_text_dialog(cx);
            }
        }));
        input.update(cx, |input, cx| input.focus(window, cx));
        self.input = Some(input);
        self.dialog = Some(mode);
        self.message = None;
        cx.notify();
    }

    fn open_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let folder = if index == 0 {
            String::new()
        } else {
            let Some(profile) = self.profiles.get(index - 1) else {
                return;
            };
            if !safe_folder_name(&profile.folder) {
                self.message = Some(
                    "This profile has an invalid data folder. Its files were left untouched."
                        .into(),
                );
                cx.notify();
                return;
            }
            profile.folder.clone()
        };
        if !self.opening.insert(folder.clone()) {
            return;
        }
        self.message = None;
        cx.notify();
        // Looking up Claude runs PowerShell, so keep it off the UI thread.
        let lookup = cx.background_executor().spawn(async { claude_package() });
        cx.spawn(async move |this, cx| {
            let package = lookup.await;
            let _ = this.update(cx, |this, cx| {
                this.opening.remove(&folder);
                match package {
                    Ok(package) => this.launch(package, &folder),
                    Err(error) => this.message = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn launch(&mut self, package: ClaudePackage, folder: &str) {
        if folder.is_empty() {
            let app = format!("shell:AppsFolder\\{}!{}", package.family, package.app_id);
            if let Err(error) = Command::new("explorer.exe").arg(app).spawn() {
                self.message = Some(format!("Could not open Claude: {error}"));
            } else {
                self.record_use("");
            }
            return;
        }
        // The profile may have been removed while Claude was being looked up.
        if !self.profiles.iter().any(|p| p.folder == folder) {
            return;
        }
        let exe = PathBuf::from(package.location)
            .join("app")
            .join("Claude.exe");
        let data = self.root.join(folder);
        match Command::new(exe)
            .arg(format!("--user-data-dir={}", data.display()))
            .spawn()
        {
            Ok(child) => {
                self.sessions
                    .entry(folder.to_owned())
                    .or_default()
                    .push(child);
                self.record_use(folder);
            }
            Err(error) => self.message = Some(format!("Could not open Claude: {error}")),
        }
    }

    fn folder_of_card(&self, index: usize) -> Option<String> {
        match index {
            0 => Some(String::new()),
            _ => self.profiles.get(index - 1).map(|p| p.folder.clone()),
        }
    }

    /// Closing Claude's window only hides it, so quitting ends the processes.
    fn quit_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        self.dialog = None;
        let Some(folder) = self.folder_of_card(index) else {
            return;
        };
        if !self.quitting.insert(folder.clone()) {
            return;
        }
        self.message = None;
        cx.notify();
        let target = folder.clone();
        let task = cx
            .background_executor()
            .spawn(async move { quit_claude(&target) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.quitting.remove(&folder);
                match result {
                    Ok(()) => {
                        this.running.remove(&folder);
                        this.sessions.remove(&folder);
                    }
                    Err(error) => this.message = Some(format!("Could not quit Claude: {error}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn record_use(&mut self, folder: &str) {
        let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return;
        };
        let now = now.as_secs();
        let saved = if folder.is_empty() {
            self.main_last_used = Some(now);
            fs::write(self.root.join("main_last_used"), now.to_string()).map_err(|e| e.to_string())
        } else {
            for profile in self.profiles.iter_mut().filter(|p| p.folder == folder) {
                profile.last_used = Some(now);
            }
            self.persist()
        };
        if let Err(error) = saved {
            self.message = Some(format!(
                "Claude opened, but the last-used time was not saved: {error}"
            ));
        }
    }

    /// The folder of the most recently opened profile; "" is the main account.
    fn last_used_folder(&self) -> Option<String> {
        self.profiles
            .iter()
            .filter_map(|p| p.last_used.map(|time| (time, p.folder.clone())))
            .chain(self.main_last_used.map(|time| (time, String::new())))
            .max_by_key(|(time, _)| *time)
            .map(|(_, folder)| folder)
    }

    fn save_text_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.dialog else { return };
        let Some(input) = &self.input else { return };
        let value = input.read(cx).value().trim().to_owned();
        if value.is_empty() {
            self.message = Some("Enter a profile name or email.".into());
            cx.notify();
            return;
        }
        self.message = None;
        match mode {
            DialogMode::Add => {
                if self
                    .profiles
                    .iter()
                    .any(|p| p.email.eq_ignore_ascii_case(&value))
                {
                    self.message = Some("That profile is already in the list.".into());
                    cx.notify();
                    return;
                }
                let folder = Uuid::new_v4().simple().to_string()[..8].to_owned();
                self.profiles.push(Profile {
                    email: value,
                    folder,
                    last_used: None,
                });
                match self.persist() {
                    Ok(()) => {
                        // Close first: a launch error then shows on the main screen.
                        self.dialog = None;
                        self.input = None;
                        self.input_events = None;
                        self.open_profile(self.profiles.len(), cx);
                        return;
                    }
                    Err(error) => {
                        self.profiles.pop();
                        self.message = Some(format!("Could not save profile: {error}"));
                    }
                }
            }
            DialogMode::Rename(index) => {
                if self
                    .profiles
                    .iter()
                    .enumerate()
                    .any(|(i, p)| i != index && p.email.eq_ignore_ascii_case(&value))
                {
                    self.message = Some("That profile name is already in use.".into());
                    cx.notify();
                    return;
                }
                if let Some(previous) = self
                    .profiles
                    .get(index)
                    .map(|profile| profile.email.clone())
                {
                    self.profiles[index].email = value;
                    if let Err(error) = self.persist() {
                        self.profiles[index].email = previous;
                        self.message = Some(format!("Could not save profile: {error}"));
                    }
                }
            }
            DialogMode::Remove(_) | DialogMode::Quit(_) => return,
        }
        if self.message.is_none() {
            self.dialog = None;
            self.input = None;
            self.input_events = None;
        }
        cx.notify();
    }

    fn remove_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(index).cloned() else {
            return;
        };
        if !safe_folder_name(&profile.folder) {
            self.message = Some(
                "This profile has an invalid data folder. Its files were left untouched.".into(),
            );
            self.dialog = None;
            cx.notify();
            return;
        }
        if let Err(error) = self.close_profile_sessions(&profile.folder) {
            self.message = Some(format!(
                "Could not close this profile's Claude process: {error}"
            ));
            self.dialog = None;
            cx.notify();
            return;
        }
        self.dialog = None;
        // Windows refuses to rename a folder while a file inside it is open, so
        // this also catches Claude windows left over from an earlier run.
        // Nothing is deleted unless the whole folder can be moved aside.
        let data = self.root.join(&profile.folder);
        let trash = self.root.join(format!("{}.removing", profile.folder));
        let had_data = data.exists();
        if had_data && let Err(error) = rename_with_retry(&data, &trash) {
            self.message = Some(format!(
                "Nothing was removed. Close this profile's Claude window and try again: {error}"
            ));
            cx.notify();
            return;
        }
        let removed = self.profiles.remove(index);
        self.menu = None;
        if let Err(error) = self.persist() {
            self.profiles.insert(index, removed);
            self.message = Some(match had_data.then(|| fs::rename(&trash, &data)) {
                Some(Err(restore)) => format!(
                    "Could not save the list: {error}. The profile data is in {}: {restore}",
                    trash.display()
                ),
                _ => format!("Nothing was removed because the list could not be saved: {error}"),
            });
        } else if had_data && let Err(error) = fs::remove_dir_all(&trash) {
            self.message = Some(format!(
                "Profile removed, but some files remain in {}: {error}",
                trash.display()
            ));
        }
        cx.notify();
    }

    fn close_profile_sessions(&mut self, folder: &str) -> Result<(), String> {
        let Some(mut children) = self.sessions.remove(folder) else {
            return Ok(());
        };
        for child in &mut children {
            let running = child
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_none();
            if !running {
                continue;
            }
            let pid = child.id().to_string();
            let output = hidden_command("taskkill.exe")
                .args(["/PID", pid.as_str(), "/T", "/F"])
                .output()
                .map_err(|error| error.to_string())?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
            }
            child.wait().map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

/// Keeps `running` up to date for as long as the window is open.
fn watch_running(cx: &mut Context<AccountsApp>) {
    cx.spawn(async move |this, cx| {
        let mut system = System::new();
        loop {
            let scan = cx.background_executor().spawn(async move {
                let running = running_profiles(&mut system);
                (system, running)
            });
            let (scanned, running) = scan.await;
            system = scanned;
            let updated = this.update(cx, |this, cx| {
                if this.running != running {
                    this.running = running;
                    cx.notify();
                }
            });
            if updated.is_err() {
                break;
            }
            cx.background_executor().timer(SCAN_EVERY).await;
        }
    })
    .detach();
}

fn quit_claude(folder: &str) -> Result<(), String> {
    // Look the processes up again: an ID from an earlier scan may be stale.
    let mut system = System::new();
    let Some(pids) = running_profiles(&mut system).remove(folder) else {
        return Ok(());
    };
    let mut failure = String::new();
    for pid in pids {
        let output = hidden_command("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            failure = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        }
    }
    // taskkill can report a helper that had already exited, so go by what is left.
    for _ in 0..10 {
        thread::sleep(Duration::from_millis(200));
        if !running_profiles(&mut system).contains_key(folder) {
            return Ok(());
        }
    }
    Err(if failure.is_empty() {
        "it is still running.".into()
    } else {
        failure
    })
}

fn running_profiles(system: &mut System) -> HashMap<String, Vec<u32>> {
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        ProcessRefreshKind::new()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet),
    );
    let mut running: HashMap<String, Vec<u32>> = HashMap::new();
    for (pid, process) in system.processes() {
        let Some(exe) = process.exe() else { continue };
        let args: Vec<String> = process
            .cmd()
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        if let Some(folder) = profile_of_process(&exe.to_string_lossy(), &args) {
            running.entry(folder).or_default().push(pid.as_u32());
        }
    }
    running
}

/// Which profile a process is the Claude desktop app for: "" for the main
/// account, or `None` if it is something else.
fn profile_of_process(exe: &str, args: &[String]) -> Option<String> {
    // Only the desktop package. Claude Code's command line is also claude.exe.
    let exe = exe.replace('/', "\\").to_ascii_lowercase();
    if !(exe.contains("\\windowsapps\\claude_") && exe.ends_with("\\claude.exe")) {
        return None;
    }
    // Helper processes (renderer, GPU and so on) carry --type=.
    if args.iter().any(|a| a.starts_with("--type=")) {
        return None;
    }
    let Some(data) = args.iter().find_map(|a| a.strip_prefix("--user-data-dir=")) else {
        return Some(String::new());
    };
    let data = data.trim_matches('"').replace('/', "\\");
    let mut parts = data.trim_end_matches('\\').rsplit('\\');
    let folder = parts.next()?;
    let parent = parts.next()?;
    parent
        .eq_ignore_ascii_case("ClaudeProfiles")
        .then(|| folder.to_owned())
}

/// A command that does not flash a console window.
fn hidden_command(program: &str) -> Command {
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

/// Processes that were just stopped can take a moment to release their files.
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..10 {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
    fs::rename(from, to)
}

fn safe_folder_name(folder: &str) -> bool {
    let path = PathBuf::from(folder);
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

struct ClaudePackage {
    family: String,
    app_id: String,
    location: String,
}

fn claude_package() -> Result<ClaudePackage, String> {
    let script = "$p=Get-AppxPackage -Name Claude | Select-Object -First 1; if(-not $p){exit 3}; $m=Get-AppxPackageManifest $p; [pscustomobject]@{family=$p.PackageFamilyName;location=$p.InstallLocation;appId=@($m.Package.Applications.Application)[0].Id}|ConvertTo-Json -Compress";
    let output = hidden_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("Could not check for Claude: {e}"))?;
    if !output.status.success() {
        return Err("Claude app was not found. Install it, then try again.".into());
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Could not read Claude app details: {e}"))?;
    Ok(ClaudePackage {
        family: value["family"]
            .as_str()
            .ok_or("Claude package name missing")?
            .to_owned(),
        app_id: value["appId"]
            .as_str()
            .ok_or("Claude app ID missing")?
            .to_owned(),
        location: value["location"]
            .as_str()
            .ok_or("Claude install path missing")?
            .to_owned(),
    })
}

impl Render for AccountsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search.read(cx).value().trim().to_lowercase();

        // Fit as many columns as the window allows, then share the width.
        let viewport = f32::from(window.viewport_size().width);
        let pad = if viewport < 720. { 20. } else { 48. };
        let content = (viewport - pad * 2.).clamp(260., 1120.);
        let columns = ((content + 20.) / 320.).floor().max(1.);
        let card_width = ((content - 20. * (columns - 1.)) / columns).floor();
        let narrow = content < 720.;

        let last_used = self.last_used_folder();
        let mut grid = div()
            .w(px(content))
            .flex()
            .flex_wrap()
            .gap_5()
            .items_start()
            .pb_6();
        let mut shown = 0;
        if "main account your normal claude profile".contains(&query) {
            shown += 1;
            grid = grid.child(profile_card(
                "Main account".into(),
                "Your normal Claude profile".into(),
                0,
                card_width,
                false,
                Status {
                    opening: self.opening.contains(""),
                    running: self.running.contains_key(""),
                    quitting: self.quitting.contains(""),
                    last_used: last_used.as_deref() == Some(""),
                },
                cx,
            ));
        }
        for (index, profile) in self.profiles.iter().enumerate() {
            if profile.email.to_lowercase().contains(&query) {
                shown += 1;
                let card_index = index + 1;
                grid = grid.child(profile_card(
                    profile.email.clone(),
                    "Separate Claude profile".into(),
                    card_index,
                    card_width,
                    self.menu == Some(card_index),
                    Status {
                        opening: self.opening.contains(&profile.folder),
                        running: self.running.contains_key(&profile.folder),
                        quitting: self.quitting.contains(&profile.folder),
                        last_used: last_used.as_deref() == Some(profile.folder.as_str()),
                    },
                    cx,
                ));
            }
        }

        let title = div()
            .flex()
            .items_center()
            .gap_4()
            .child(brand_mark())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_3xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Claude Accounts"),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(format!(
                        "Choose a profile to open Claude \u{b7} {} profiles",
                        self.profiles.len() + 1,
                    ))),
            );
        let mut search = div().child(
            Input::new(&self.search)
                .large()
                .w_full()
                .h(px(44.))
                .bg(rgb(SURFACE))
                .rounded(px(12.))
                .border_1()
                .border_color(rgb(BORDER))
                .text_color(rgb(INK)),
        );
        search = if narrow {
            search.flex_1().min_w_0()
        } else {
            search.w(px(260.))
        };
        let mut tools = div()
            .flex()
            .items_center()
            .gap_3()
            .child(search)
            .child(action_button(
                "add-profile",
                "+  Add profile",
                ACCENT,
                cx.listener(|this, _, window, cx| {
                    this.menu = None;
                    this.begin_text_dialog(DialogMode::Add, window, cx);
                }),
            ));
        if narrow {
            tools = tools.w_full();
        }
        let header = div()
            .w(px(content))
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap_5()
            .child(title)
            .child(tools);

        let mut body = div()
            .relative()
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(INK))
            .font_family("Segoe UI")
            .py(px(pad))
            .flex()
            .flex_col()
            .items_center()
            .gap_7()
            .child(header)
            .child(
                div()
                    .id("profile-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(grid)
                    .children((shown == 0).then(|| {
                        div()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child("No profiles match your search.")
                    })),
            );

        if let Some(message) = &self.message
            && self.dialog.is_none()
        {
            body = body.child(
                div()
                    .w(px(content))
                    .text_sm()
                    .text_color(rgb(DANGER_TEXT))
                    .child(message.clone()),
            );
        }

        // Clicking anywhere outside an open card menu closes it.
        if self.menu.is_some() {
            body = body.child(deferred(
                div()
                    .id("menu-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = None;
                        cx.notify();
                    })),
            ));
        }

        if let Some(mode) = self.dialog {
            let title = match mode {
                DialogMode::Add => "Add profile",
                DialogMode::Rename(_) => "Rename profile",
                DialogMode::Remove(_) => "Remove profile?",
                DialogMode::Quit(_) => "Quit Claude?",
            };
            let description = match mode {
                DialogMode::Add => "Choose a label, then sign in to Claude in the new window.".to_owned(),
                DialogMode::Rename(_) => "This only changes the label. Existing profile data stays in place.".to_owned(),
                DialogMode::Remove(index) => self.profiles.get(index).map(|p| format!(
                    "Remove {} and delete its local data? Claude sessions launched from this app will be closed.", p.email,
                )).unwrap_or_default(),
                DialogMode::Quit(index) => {
                    let name = match index {
                        0 => "the main account".to_owned(),
                        _ => self.profiles.get(index - 1).map(|p| p.email.clone()).unwrap_or_default(),
                    };
                    format!("Quit Claude for {name}? Anything it is still working on will stop.")
                }
            };
            let mut card = div()
                .w(px((viewport - 40.).min(440.)))
                .bg(rgb(SURFACE))
                .rounded(px(20.))
                .border_1()
                .border_color(rgb(BORDER))
                .shadow_lg()
                .p_8()
                .flex()
                .flex_col()
                .gap_5()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(title),
                )
                .child(div().text_sm().text_color(rgb(MUTED)).child(description));
            let cancel = cx.listener(
                |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx| {
                    this.dialog = None;
                    this.input = None;
                    this.input_events = None;
                    this.message = None;
                    cx.notify();
                },
            );
            if matches!(mode, DialogMode::Add | DialogMode::Rename(_)) {
                if let Some(input) = &self.input {
                    card = card.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Profile name or email"),
                            )
                            .child(
                                Input::new(input)
                                    .large()
                                    .w_full()
                                    .h(px(48.))
                                    .bg(rgb(SURFACE_ALT))
                                    .rounded(px(12.))
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .text_color(rgb(INK)),
                            ),
                    );
                }
                if let Some(error) = &self.message {
                    card = card.child(
                        div()
                            .text_sm()
                            .text_color(rgb(DANGER_TEXT))
                            .child(error.clone()),
                    );
                }
                let save = if matches!(mode, DialogMode::Add) {
                    "Save and sign in"
                } else {
                    "Save"
                };
                card = card.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(action_button(
                            "cancel-dialog",
                            "Cancel",
                            SURFACE_ALT,
                            cancel,
                        ))
                        .child(action_button(
                            "save-dialog",
                            save,
                            ACCENT,
                            cx.listener(|this, _, _, cx| this.save_text_dialog(cx)),
                        )),
                );
            } else if let DialogMode::Quit(index) = mode {
                card = card.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(action_button("cancel-quit", "Cancel", SURFACE_ALT, cancel))
                        .child(action_button(
                            "confirm-quit",
                            "Quit Claude",
                            DANGER,
                            cx.listener(move |this, _, _, cx| {
                                this.quit_profile(index, cx);
                            }),
                        )),
                );
            } else {
                card = card.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(action_button(
                            "cancel-remove",
                            "Cancel",
                            SURFACE_ALT,
                            cancel,
                        ))
                        .child(action_button(
                            "confirm-remove",
                            "Remove profile",
                            DANGER,
                            cx.listener(|this, _, _, cx| {
                                if let Some(DialogMode::Remove(index)) = this.dialog {
                                    this.remove_profile(index, cx);
                                }
                            }),
                        )),
                );
            }
            body = body.child(
                div()
                    .id("profile-dialog-overlay")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(hsla(0., 0., 0., 0.65))
                    .child(card)
                    .with_animation(
                        "dialog-fade",
                        Animation::new(Duration::from_millis(140)),
                        |overlay, delta| overlay.opacity(delta),
                    ),
            );
        }
        body
    }
}

fn brand_mark() -> impl IntoElement {
    div()
        .w(px(48.))
        .h(px(48.))
        .bg(rgb(SURFACE_ALT))
        .rounded_lg()
        .border_1()
        .border_color(rgb(BORDER))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(logo_profile(ACCENT, px(24.)))
                .child(logo_profile(0x16765E, px(30.)))
                .child(logo_profile(0xA95D31, px(24.))),
        )
}

fn logo_profile(color: u32, height: gpui::Pixels) -> impl IntoElement {
    div()
        .w(px(8.))
        .h(height)
        .bg(rgb(color))
        .rounded_md()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .child(div().w(px(3.)).h(px(3.)).bg(rgb(INK)).rounded_lg())
        .child(div().w(px(5.)).h(px(5.)).bg(rgb(INK)).rounded_md())
}

struct Status {
    opening: bool,
    running: bool,
    quitting: bool,
    last_used: bool,
}

fn badge(label: &'static str, background: u32, color: u32) -> impl IntoElement {
    div()
        .flex_none()
        .px_2()
        .rounded(px(6.))
        .bg(rgb(background))
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .child(label)
}

fn profile_card(
    title: String,
    subtitle: String,
    index: usize,
    width: f32,
    menu_open: bool,
    status: Status,
    cx: &mut Context<AccountsApp>,
) -> impl IntoElement {
    let is_main = index == 0;
    let initials = title
        .chars()
        .next()
        .unwrap_or('A')
        .to_uppercase()
        .to_string();
    let (avatar, avatar_text) = match index % 6 {
        0 => (0x2E2C5E, 0xC9C7FF),
        1 => (0x17382E, 0x8FE0C2),
        2 => (0x43291A, 0xFFBD8F),
        3 => (0x182F47, 0x9FCBF5),
        4 => (0x421E32, 0xF5A9CD),
        _ => (0x3A3216, 0xEAD58A),
    };
    let border = if status.running {
        RUNNING
    } else if is_main {
        ACCENT_BORDER
    } else {
        BORDER
    };
    let mut identity = div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_none()
                .w(px(48.))
                .h(px(48.))
                .bg(rgb(avatar))
                .rounded(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .text_lg()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(avatar_text))
                .child(initials),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .truncate()
                        .text_base()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                // Badges take the subtitle's place, so cards keep one height.
                .child(if status.running || status.last_used {
                    div()
                        .flex()
                        .items_center()
                        .h(px(23.))
                        .gap_2()
                        .children(
                            status
                                .running
                                .then(|| badge("Running", RUNNING_DIM, RUNNING)),
                        )
                        .children(
                            status
                                .last_used
                                .then(|| badge("Last used", ACCENT_DIM, ACCENT_TEXT)),
                        )
                } else {
                    div()
                        .truncate()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(subtitle)
                }),
        );
    if !is_main {
        identity = identity.child(action_button(
            format!("profile-menu-{index}"),
            "...",
            SURFACE,
            cx.listener(move |this, _, _, cx| {
                this.menu = Some(index);
                cx.notify();
            }),
        ));
    }
    let mut card = div()
        .relative()
        .w(px(width))
        .p_5()
        .bg(rgb(SURFACE))
        .rounded(px(18.))
        .border_1()
        .border_color(rgb(border))
        .hover(|style| style.border_color(rgb(ACCENT_BORDER)))
        .flex()
        .flex_col()
        .gap_6()
        .child(identity);
    let (open_color, open_text) = if is_main {
        (ACCENT, 0xFFFFFF)
    } else {
        (ACCENT_DIM, ACCENT_TEXT)
    };
    let open = div()
        .id(format!("open-profile-{index}"))
        .flex_1()
        .h(px(44.))
        .bg(rgb(open_color))
        .rounded(px(12.))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(open_text))
        .hover(|style| style.opacity(0.88))
        .active(|style| style.opacity(0.72))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_profile(index, cx);
            cx.notify();
        }))
        .child(if status.opening { "Opening..." } else { "Open" });
    let mut actions = div().flex().gap_2().child(open);
    if status.running {
        let label = if status.quitting {
            "Quitting..."
        } else {
            "Quit"
        };
        actions = actions.child(action_button(
            format!("quit-profile-{index}"),
            label,
            SURFACE_ALT,
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.message = None;
                this.dialog = Some(DialogMode::Quit(index));
                cx.notify();
            }),
        ));
    }
    card = card.child(actions);
    if menu_open && !is_main {
        // Floats above the other cards without changing any card's size.
        let menu = div()
            .absolute()
            .top(px(68.))
            .right(px(16.))
            .w(px(168.))
            .p_1()
            .bg(rgb(SURFACE))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(BORDER))
            .shadow_lg()
            .occlude()
            .flex()
            .flex_col()
            .child(menu_item(
                format!("rename-profile-{index}"),
                "Rename",
                INK,
                cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    this.begin_text_dialog(DialogMode::Rename(index - 1), window, cx);
                }),
            ))
            .child(menu_item(
                format!("remove-profile-{index}"),
                "Remove...",
                DANGER_TEXT,
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.dialog = Some(DialogMode::Remove(index - 1));
                    this.message = None;
                    cx.notify();
                }),
            ));
        card = card.child(deferred(menu).with_priority(1));
    }
    card
}

fn menu_item(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    color: u32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(44.))
        .px_3()
        .rounded(px(8.))
        .cursor_pointer()
        .flex()
        .items_center()
        .text_sm()
        .text_color(rgb(color))
        .hover(|style| style.bg(rgb(SURFACE_ALT)))
        .on_click(on_click)
        .child(label)
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    color: u32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let foreground = if color == ACCENT || color == DANGER {
        0xFFFFFF
    } else {
        INK
    };
    div()
        .id(id)
        .flex_none()
        .h(px(44.))
        .px_4()
        .bg(rgb(color))
        .rounded(px(12.))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(foreground))
        .hover(|style| style.opacity(0.88))
        .active(|style| style.opacity(0.72))
        .on_click(on_click)
        .child(label)
}

fn main() {
    application().run(|cx: &mut App| {
        gpui_component::init(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(420.), px(480.))),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| AccountsApp::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::profile_of_process;

    const APP: &str = r"C:\Program Files\WindowsApps\Claude_1.0.0.0_x64__abc\app\Claude.exe";

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn main_account_has_no_data_dir() {
        assert_eq!(
            profile_of_process(APP, &args(&["Claude.exe"])),
            Some(String::new())
        );
    }

    #[test]
    fn profile_is_named_by_its_folder() {
        let data = r"--user-data-dir=C:\Users\a b\AppData\Roaming\ClaudeProfiles\1a2b3c4d";
        assert_eq!(
            profile_of_process(APP, &args(&["Claude.exe", data])),
            Some("1a2b3c4d".into())
        );
    }

    #[test]
    fn helpers_and_other_programs_are_ignored() {
        assert_eq!(
            profile_of_process(APP, &args(&["Claude.exe", "--type=renderer"])),
            None
        );
        assert_eq!(
            profile_of_process(r"C:\Users\a\.local\bin\claude.exe", &args(&["claude"])),
            None
        );
        let other = r"--user-data-dir=C:\Temp\elsewhere";
        assert_eq!(profile_of_process(APP, &args(&["Claude.exe", other])), None);
    }
}
