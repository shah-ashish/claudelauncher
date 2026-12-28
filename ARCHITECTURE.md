# Profile Launcher architecture

Status: step 2 done. `domain`, `storage`, `platform` and `strategies` exist. The app is
still one file in `crates/launcher` and does not use them yet.

The launcher becomes a general tool: a user adds any supported app and creates
separate profiles for it. The code is split into layers with fixed contracts, so
a new app type or a UI change stays inside its own part.

## Goals and principles

- **One job per part.** Screens show things, services decide, and adapters talk to Windows and the disk.
- **Depend on contracts.** Services use Rust traits, never a concrete file store or process tool.
- **Extend by adding.** A new way to separate profiles is one new file plus one registration line.
- **Never break what works.** Existing Claude profiles and sign-ins stay where they are.
- **Be honest about support.** An app is marked verified only after two of its profiles have been tested.

Windows is the only target for now.

## Layers and module layout

The project becomes a Cargo workspace with one crate per layer. The compiler then
rejects a forbidden dependency, such as a screen reading files directly.

```text
Cargo.toml                  workspace
AGENTS.md                   rules for every agent
crates/
  domain/src/               types and traits only
    app.rs  profile.rs  isolation.rs  ports.rs  error.rs
  services/src/             use cases
    profiles.rs  apps.rs  sessions.rs
  storage/src/              JSON files, backup, migration
    repository.rs  data_dirs.rs  migrate.rs
  platform/src/             Windows only
    launcher.rs  processes.rs  packages.rs
  strategies/src/           one file per isolation method
    chromium.rs  vscode.rs  firefox.rs  custom.rs
  ui/src/                   GPUI screens
    theme.rs  state.rs  views/  components/
  launcher/src/main.rs      creates the parts and connects them
```

| Crate | May depend on | Must not contain |
| --- | --- | --- |
| domain | nothing internal | files, processes, GPUI |
| services | domain | files, processes, GPUI |
| storage | domain | GPUI, process code |
| platform | domain | GPUI, JSON storage |
| strategies | domain | GPUI, files |
| ui | domain, services | files, processes |
| launcher | all | business rules |

Arrows mean "depends on". The launcher crate connects the parts at startup.

```mermaid
flowchart TD
  ui --> services
  ui --> domain
  services --> domain
  storage --> domain
  platform --> domain
  strategies --> domain
```

## Core types and traits (OOP in Rust)

Rust has no class inheritance, but it covers the other object-oriented ideas well.
Traits and composition replace parent classes.

| OOP idea | How it is written here |
| --- | --- |
| Encapsulation | private fields, changed only through methods |
| Abstraction | traits such as `ProfileRepository` |
| Polymorphism | `Box<dyn IsolationStrategy>` chosen per app |
| Reuse | a type holds another type instead of inheriting |

```rust
pub struct AppDefinition {
    id: AppId,
    name: String,
    target: LaunchTarget,      // Executable(path) or StorePackage(name)
    strategy: StrategyId,
    data_root: PathBuf,        // where this app's profiles live
}

pub struct Profile {
    id: ProfileId,
    app: AppId,
    name: String,
    kind: ProfileKind,         // Default, or Managed(folder)
    last_used: Option<Timestamp>,
}

pub trait IsolationStrategy: Send + Sync {
    fn launch_spec(&self, profile_dir: Option<&Path>) -> LaunchSpec; // args + env
    fn owns(&self, process: &ProcessInfo, executable: &Path, profile_dir: Option<&Path>) -> bool;
    fn can_detect_running(&self) -> bool;
}

pub trait ProfileRepository {
    fn load(&self) -> Result<Catalog, StoreError>;
    fn save(&self, catalog: &Catalog) -> Result<(), StoreError>;
}

pub trait ProcessController: Send + Sync {
    fn resolve(&self, target: &LaunchTarget) -> Result<PathBuf, LaunchError>;
    fn list(&self) -> Vec<ProcessInfo>;
    fn start(&self, target: &LaunchTarget, spec: &LaunchSpec) -> Result<Pid, LaunchError>;
    fn stop_tree(&self, pid: Pid) -> Result<(), StopError>;
}
```

`ProfileDirs` (safe folder removal) and `InstalledApps` (the scan behind "Add app")
are also in `crates/domain`, which holds the exact definitions.

`ProfileService`, `AppService` and `SessionService` receive these traits when they
are created. Tests pass in fake versions, so most rules can be tested without Windows.

## Main flows

Every action goes the same way: the screen calls a service, the service uses
traits, and the result updates the screen. Slow work runs in the background.

### Open a profile

1. `ui` asks `SessionService` to open a profile and shows "Opening...".
2. The service loads the profile and its app's strategy.
3. The strategy builds the arguments and environment.
4. `ProcessController` starts the app.
5. `ProfileService` saves the last-used time, and the screen updates.

### Watch and quit

1. Every 3 seconds, `SessionService` lists processes and asks each app's strategy which profile owns them.
2. Quit asks for confirmation, scans again, stops that profile's processes and checks they are gone.

Some custom methods can't be detected from a process. Their cards track only what
this launcher started.

### Remove a profile

1. Confirm, then quit the profile if it is running.
2. Move its folder aside; if Windows refuses, delete nothing.
3. Save the list, restoring the folder if the save fails.
4. Delete the moved folder.

A default profile can never be removed.

### Add an app

An app is verified only after a two-profile test.

```mermaid
flowchart TD
  A[Pick the app] --> B[Choose a method]
  B --> C[Create two test profiles]
  C --> D[Open both]
  D --> E{Are they separate?}
  E -- yes --> F[Save as verified]
  E -- no --> G[Change method or save as not verified]
```

## Screens

Home lists the added apps, each app opens its profiles, and "Add app" lists only
apps installed on the computer. The flow, screens and styles are in
[ui/README.md](ui/README.md).

## Data storage and migration

One versioned file, `%APPDATA%\ProfileLauncher\apps.json`, lists every app and its
profiles. New apps keep their profile folders under
`ProfileLauncher\profiles\<app id>\`.

Migration runs once, on the first start:

1. Read the existing `ClaudeProfiles\accounts.json` and `main_last_used`.
2. Create a Claude app entry whose `data_root` stays `%APPDATA%\ClaudeProfiles`.
3. Write `apps.json` through a temporary file, then rename it into place.
4. Leave the old files untouched as a fallback.

Profile folders don't move, so you shouldn't need to sign in again. If an old file
can't be read, the launcher shows the error and writes nothing.

Falling back to the old version is safe for existing profiles. It won't see
profiles added after the move.

## Working rules for agents

The rules are in [AGENTS.md](AGENTS.md).

## Build plan and task ownership

Contracts come first; after that, several agents can work side by side. The app
must still run at the end of every step.

| Step | Work | Can run alongside | Done when |
| --- | --- | --- | --- |
| 0 | Windows build check on GitHub Actions, AGENTS.md | nothing | every pull request is built and tested on Windows |
| 1 | Workspace and domain contracts | nothing | current app runs unchanged |
| 2a | storage and migration | 2b, 2c | old data loads in tests |
| 2b | platform: launch, detect, quit | 2a, 2c | same behavior as today |
| 2c | strategies: Chromium first | 2a, 2b | matching rules tested |
| 3 | services | UI components | rules tested with fakes |
| 4 | move UI to services, delete old main.rs | nothing | every current feature works |
| 5 | app list, Add app, profile test | VS Code strategy | Chrome profiles work |
| 6 | Firefox and custom methods, rename | docs | unverified apps are labelled |

Step 0 matters most: it checks every change on Windows before it reaches you.
