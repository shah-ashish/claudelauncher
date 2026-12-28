# Claude Accounts

Rust desktop launcher built with GPUI. Profile labels and local profile data
remain on this Windows device.

## Profile storage

The app stores its data under `%APPDATA%\ClaudeProfiles` (usually
`C:\Users\<username>\AppData\Roaming\ClaudeProfiles`). `accounts.json` stores
the saved profile list. Each profile subfolder stores that profile's separate
local Claude app data. Before the app updates the profile list, it backs up the
file to `accounts.json.bak`.

## Build and launch

Run these commands from this folder in a Windows Developer PowerShell with the
Rust MSVC toolchain and Visual Studio C++ Build Tools installed:

```powershell
cargo run
cargo build --release
```

The release executable is `target\release\claude-accounts.exe`.

The profile-stack logo is in the header and in the Windows executable icon. Its
vector source is `assets/claude-accounts.svg`; the Windows icon is
`assets/claude-accounts.ico`.

The code is a Cargo workspace; see `ARCHITECTURE.md`.
