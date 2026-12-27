#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{
    App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, TaskExt,
    Window, WindowBounds, WindowOptions, div, hsla, px, rgb, size,
};
use gpui_component::{Root, input::{Input, InputEvent, InputState}};
use gpui_platform::application;
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, env, fs, io::Write, path::{Component, Path, PathBuf}, process::{Child, Command}, thread, time::Duration};
use uuid::Uuid;

const INK: u32 = 0xECECF2;
const MUTED: u32 = 0xA1A3B0;
const SURFACE: u32 = 0x1A1B22;
const SURFACE_ALT: u32 = 0x24252E;
const BORDER: u32 = 0x2E303A;
const CANVAS: u32 = 0x101116;
const ACCENT: u32 = 0x5146D5;
const ACCENT_DIM: u32 = 0x302C5C;
const DANGER: u32 = 0xB83E50;

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    email: String,
    folder: String,
}

#[derive(Clone, Copy, PartialEq)]
enum DialogMode {
    Add,
    Rename(usize),
    Remove(usize),
}

struct AccountsApp {
    profiles: Vec<Profile>,
    selected: usize,
    dialog: Option<DialogMode>,
    input: Option<Entity<InputState>>,
    input_events: Option<Subscription>,
    /// Folders of profiles being launched; the main account is "".
    opening: HashSet<String>,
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
                Ok(serde_json::Value::Array(items)) => match serde_json::from_value::<Vec<Profile>>(serde_json::Value::Array(items)) {
                    Ok(profiles) => (profiles, None),
                    Err(error) => (Vec::new(), Some(format!("Could not read saved profiles: {error}"))),
                },
                Ok(value @ serde_json::Value::Object(_)) => match serde_json::from_value::<Profile>(value) {
                    Ok(profile) => (vec![profile], None),
                    Err(error) => (Vec::new(), Some(format!("Could not read saved profiles: {error}"))),
                },
                Ok(_) => (Vec::new(), Some("Saved profile data has an unexpected format.".into())),
                Err(error) => (Vec::new(), Some(format!("Could not read saved profiles: {error}"))),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Vec::new(), None),
            Err(error) => (Vec::new(), Some(format!("Could not read saved profiles: {error}"))),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search profiles"));
        Self {
            profiles,
            selected: 0,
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
            return Err(format!("Saved profiles were not changed because the existing file could not be read: {error}"));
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
        file.write_all(json.as_bytes()).and_then(|()| file.sync_all()).map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(temp, path).map_err(|e| e.to_string())
    }

    fn begin_text_dialog(&mut self, mode: DialogMode, window: &mut Window, cx: &mut Context<Self>) {
        let initial = match mode {
            DialogMode::Rename(index) => self.profiles.get(index).map(|p| p.email.as_str()).unwrap_or(""),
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
        self.input = Some(input);
        self.dialog = Some(mode);
        self.message = None;
        cx.notify();
    }

    fn open_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let folder = if index == 0 {
            String::new()
        } else {
            let Some(profile) = self.profiles.get(index - 1) else { return };
            if !safe_folder_name(&profile.folder) {
                self.message = Some("This profile has an invalid data folder. Its files were left untouched.".into());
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
            }
            return;
        }
        // The profile may have been removed while Claude was being looked up.
        if !self.profiles.iter().any(|p| p.folder == folder) {
            return;
        }
        let exe = PathBuf::from(package.location).join("app").join("Claude.exe");
        let data = self.root.join(folder);
        match Command::new(exe).arg(format!("--user-data-dir={}", data.display())).spawn() {
            Ok(child) => self.sessions.entry(folder.to_owned()).or_default().push(child),
            Err(error) => self.message = Some(format!("Could not open Claude: {error}")),
        }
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
                if self.profiles.iter().any(|p| p.email.eq_ignore_ascii_case(&value)) {
                    self.message = Some("That profile is already in the list.".into());
                    cx.notify();
                    return;
                }
                let folder = Uuid::new_v4().simple().to_string()[..8].to_owned();
                self.profiles.push(Profile { email: value, folder });
                self.selected = self.profiles.len();
                match self.persist() {
                    Ok(()) => {
                        // Close first: a launch error then shows on the main screen.
                        self.dialog = None;
                        self.input = None;
                        self.input_events = None;
                        self.open_profile(self.selected, cx);
                        return;
                    }
                    Err(error) => {
                        self.profiles.pop();
                        self.selected = 0;
                        self.message = Some(format!("Could not save profile: {error}"));
                    }
                }
            }
            DialogMode::Rename(index) => {
                if self.profiles.iter().enumerate().any(|(i, p)| i != index && p.email.eq_ignore_ascii_case(&value)) {
                    self.message = Some("That profile name is already in use.".into());
                    cx.notify();
                    return;
                }
                if let Some(previous) = self.profiles.get(index).map(|profile| profile.email.clone()) {
                    self.profiles[index].email = value;
                    self.selected = index + 1;
                    if let Err(error) = self.persist() {
                        self.profiles[index].email = previous;
                        self.message = Some(format!("Could not save profile: {error}"));
                    }
                }
            }
            DialogMode::Remove(_) => return,
        }
        if self.message.is_none() {
            self.dialog = None;
            self.input = None;
            self.input_events = None;
        }
        cx.notify();
    }

    fn remove_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(index).cloned() else { return };
        if !safe_folder_name(&profile.folder) {
            self.message = Some("This profile has an invalid data folder. Its files were left untouched.".into());
            self.dialog = None;
            cx.notify();
            return;
        }
        if let Err(error) = self.close_profile_sessions(&profile.folder) {
            self.message = Some(format!("Could not close this profile's Claude process: {error}"));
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
        if had_data {
            if let Err(error) = rename_with_retry(&data, &trash) {
                self.message = Some(format!("Nothing was removed. Close this profile's Claude window and try again: {error}"));
                cx.notify();
                return;
            }
        }
        let removed = self.profiles.remove(index);
        self.selected = 0;
        self.menu = None;
        if let Err(error) = self.persist() {
            self.profiles.insert(index, removed);
            self.message = Some(match had_data.then(|| fs::rename(&trash, &data)) {
                Some(Err(restore)) => format!("Could not save the list: {error}. The profile data is in {}: {restore}", trash.display()),
                _ => format!("Nothing was removed because the list could not be saved: {error}"),
            });
        } else if had_data {
            if let Err(error) = fs::remove_dir_all(&trash) {
                self.message = Some(format!("Profile removed, but some files remain in {}: {error}", trash.display()));
            }
        }
        cx.notify();
    }

    fn close_profile_sessions(&mut self, folder: &str) -> Result<(), String> {
        let Some(mut children) = self.sessions.remove(folder) else { return Ok(()) };
        for child in &mut children {
            let running = child.try_wait().map_err(|error| error.to_string())?.is_none();
            if !running { continue; }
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

/// A command that does not flash a console window.
fn hidden_command(program: &str) -> Command {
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

struct ClaudePackage { family: String, app_id: String, location: String }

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
        family: value["family"].as_str().ok_or("Claude package name missing")?.to_owned(),
        app_id: value["appId"].as_str().ok_or("Claude app ID missing")?.to_owned(),
        location: value["location"].as_str().ok_or("Claude install path missing")?.to_owned(),
    })
}

impl Render for AccountsApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut grid = div().flex().flex_wrap().gap_5().items_start();
        if query.is_empty() || "main account your normal claude profile".contains(&query) {
            grid = grid.child(profile_card(
                "Main account".into(), "Your normal Claude profile".into(), 0, true,
                self.selected == 0, self.menu == Some(0), self.opening.contains(""), cx,
            ));
        }
        for (index, profile) in self.profiles.iter().enumerate() {
            if profile.email.to_lowercase().contains(&query) {
                let card_index = index + 1;
                grid = grid.child(profile_card(
                    profile.email.clone(), "Separate Claude profile".into(), card_index, false,
                    self.selected == card_index, self.menu == Some(card_index),
                    self.opening.contains(&profile.folder), cx,
                ));
            }
        }

        let header = div().flex().items_center().justify_between().gap_6()
            .child(div().flex().items_center().gap_4()
                .child(brand_mark())
                .child(div().flex().flex_col().gap_1()
                    .child(div().text_3xl().font_weight(gpui::FontWeight::BOLD).child("Claude Accounts"))
                    .child(div().text_sm().text_color(rgb(MUTED)).child(format!(
                        "Choose a profile to open Claude | {} profiles", self.profiles.len() + 1,
                    )))))
            .child(div().flex().items_center().gap_3()
                .child(Input::new(&self.search).w(px(260.)).h(px(44.)).bg(rgb(SURFACE))
                    .rounded_md().border_1().border_color(rgb(BORDER)).text_color(rgb(INK)))
                .child(action_button("add-profile", "+  Add profile", ACCENT, cx.listener(|this, _, window, cx| {
                    this.begin_text_dialog(DialogMode::Add, window, cx);
                }))));

        let mut body = div().size_full().bg(rgb(CANVAS)).text_color(rgb(INK)).font_family("Segoe UI")
            .px(px(80.)).py(px(56.)).flex().flex_col().gap_7()
            .child(header)
            .child(div().id("profile-scroll").overflow_y_scroll().flex_1().child(grid));

        if let Some(message) = &self.message {
            if self.dialog.is_none() {
                body = body.child(div().text_sm().text_color(rgb(0xF07482)).child(message.clone()));
            }
        }

        if let Some(mode) = self.dialog {
            let title = match mode {
                DialogMode::Add => "Add profile",
                DialogMode::Rename(_) => "Rename profile",
                DialogMode::Remove(_) => "Remove profile?",
            };
            let description = match mode {
                DialogMode::Add => "Choose a label, then sign in to Claude in the new window.".to_owned(),
                DialogMode::Rename(_) => "This only changes the label. Existing profile data stays in place.".to_owned(),
                DialogMode::Remove(index) => self.profiles.get(index).map(|p| format!(
                    "Remove {} and delete its local data? Claude sessions launched from this app will be closed.", p.email,
                )).unwrap_or_default(),
            };
            let mut card = div().w(px(440.)).bg(rgb(SURFACE)).rounded_lg().border_1()
                .border_color(rgb(BORDER)).p_8().flex().flex_col().gap_4()
                .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD).child(title))
                .child(div().text_sm().text_color(rgb(MUTED)).child(description));
            if matches!(mode, DialogMode::Add | DialogMode::Rename(_)) {
                card = card.child(div().flex().flex_col().gap_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Profile name or email")));
                if let Some(input) = &self.input {
                    card = card.child(Input::new(input).w_full().h(px(48.)).bg(rgb(SURFACE_ALT))
                        .rounded_md().border_1().border_color(rgb(BORDER)).text_color(rgb(INK)));
                }
                if let Some(error) = &self.message {
                    card = card.child(div().text_sm().text_color(rgb(0xF07482)).child(error.clone()));
                }
                card = card.child(div().flex().justify_end().gap_2().pt_2()
                    .child(action_button("cancel-dialog", "Cancel", SURFACE_ALT, cx.listener(|this, _, _, cx| {
                        this.dialog = None; this.input = None; this.input_events = None; this.message = None; cx.notify();
                    })))
                    .child(action_button("save-dialog", "Save and sign in", ACCENT, cx.listener(|this, _, _, cx| {
                        this.save_text_dialog(cx)
                    }))));
            } else {
                card = card.child(div().flex().justify_end().gap_2().pt_2()
                    .child(action_button("cancel-remove", "Cancel", SURFACE_ALT, cx.listener(|this, _, _, cx| {
                        this.dialog = None; cx.notify();
                    })))
                    .child(action_button("confirm-remove", "Remove profile", DANGER, cx.listener(|this, _, _, cx| {
                        if let Some(DialogMode::Remove(index)) = this.dialog {
                            this.remove_profile(index, cx);
                        }
                    }))));
            }
            body = body.child(div().id("profile-dialog-overlay").absolute().inset_0().occlude().flex()
                .items_center().justify_center().bg(hsla(0., 0., 0., 0.76)).child(card));
        }
        body
    }
}

fn brand_mark() -> impl IntoElement {
    div().w(px(48.)).h(px(48.)).bg(rgb(SURFACE_ALT)).rounded_lg().border_1()
        .border_color(rgb(BORDER)).flex().items_center().justify_center()
        .child(div().flex().items_center().gap_1()
            .child(logo_profile(ACCENT, px(24.)))
            .child(logo_profile(0x16765E, px(30.)))
            .child(logo_profile(0xA95D31, px(24.))))
}

fn logo_profile(color: u32, height: gpui::Pixels) -> impl IntoElement {
    div().w(px(8.)).h(height).bg(rgb(color)).rounded_md().flex().flex_col()
        .items_center().justify_center().gap_1()
        .child(div().w(px(3.)).h(px(3.)).bg(rgb(INK)).rounded_lg())
        .child(div().w(px(5.)).h(px(5.)).bg(rgb(INK)).rounded_md())
}

fn profile_card(
    title: String,
    subtitle: String,
    index: usize,
    is_main: bool,
    selected: bool,
    menu_open: bool,
    opening: bool,
    cx: &mut Context<AccountsApp>,
) -> impl IntoElement {
    let initials = title.chars().next().unwrap_or('A').to_uppercase().to_string();
    let title = if title.chars().count() > 27 {
        format!("{}...", title.chars().take(24).collect::<String>())
    } else { title };
    let (avatar, avatar_text) = match index % 6 {
        0 => (0x343064, 0xC2BCFF),
        1 => (0x12382F, 0x83DDBB),
        2 => (0x452A1C, 0xFFC08C),
        3 => (0x163149, 0x9BCBFF),
        4 => (0x482239, 0xF3A0C4),
        _ => (0x3E3718, 0xE7D37D),
    };
    let border = if selected { 0x7971E5 } else { BORDER };
    let card_height = if menu_open { px(210.) } else { px(158.) };
    let mut identity = div().flex().items_center().gap_3()
        .child(div().w(px(48.)).h(px(48.)).bg(rgb(avatar)).rounded_lg().flex()
            .items_center().justify_center().text_xl().font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(avatar_text)).child(initials))
        .child(div().flex_1().flex().flex_col().gap_1()
            .child(div().text_base().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
            .child(div().text_sm().text_color(rgb(MUTED)).child(subtitle)));
    if !is_main {
        identity = identity.child(action_button(format!("profile-menu-{index}"), "...", SURFACE, cx.listener(move |this, _, _, cx| {
            this.menu = if this.menu == Some(index) { None } else { Some(index) };
            cx.notify();
        })));
    }
    let mut card = div().id(("profile-card", index)).w(px(360.)).h(card_height).p_5()
        .bg(rgb(SURFACE)).rounded_lg().border_1().border_color(rgb(border))
        .flex().flex_col().justify_between()
        .on_click(cx.listener(move |this, _, _, cx| { this.selected = index; cx.notify(); }))
        .child(identity);
    if menu_open && !is_main {
        card = card.child(div().flex().justify_end().gap_2()
            .child(action_button(format!("rename-profile-{index}"), "Rename", SURFACE_ALT, cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.begin_text_dialog(DialogMode::Rename(index - 1), window, cx);
            })))
            .child(action_button(format!("remove-profile-{index}"), "Remove", DANGER, cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.dialog = Some(DialogMode::Remove(index - 1));
                this.message = None;
                cx.notify();
            }))));
    }
    let open_color = if is_main { ACCENT } else { ACCENT_DIM };
    card = card.child(div().id(format!("open-profile-{index}")).w_full().h(px(44.)).bg(rgb(open_color))
        .rounded_md().cursor_pointer().flex().items_center().justify_center().text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(INK))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected = index;
            this.open_profile(index, cx);
            cx.notify();
        })).child(if opening { "Opening..." } else { "Open" }));
    card
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    color: u32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let foreground = if color == ACCENT || color == DANGER { 0xFFFFFF } else { INK };
    div().id(id).px_4().py_3().bg(rgb(color)).rounded_md().cursor_pointer().flex()
        .items_center().justify_center().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(foreground)).on_click(on_click).child(label)
}

fn main() {
    application().run(|cx: &mut App| {
        gpui_component::init(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(760.)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |window, cx| {
                let view = cx.new(|cx| AccountsApp::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        ).detach_and_log_err(cx);
        cx.activate(true);
    });
}
