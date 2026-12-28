# UI design

Read this before changing any screen. It is the reference for how the app should
look and behave. The screens are planned; the current app in `src/main.rs` only
has the Claude profiles screen.

This folder holds design files, not app code. UI code belongs in `src/main.rs`
today and in `crates/ui` once the workspace exists (see `ARCHITECTURE.md`).

## User flow

```mermaid
flowchart TD
  S[Open the launcher] --> H{Any apps added?}
  H -- no --> E[Home: Add app button]
  H -- yes --> A[Home: app cards]
  E --> L[Add app: installed apps]
  A -- Add app --> L
  L -- Add --> A
  A -- View profiles --> P[App profiles]
  P -- Home --> A
```

## Screens

| Screen | Shows | Actions | Design file |
| --- | --- | --- | --- |
| Home, no apps | short explanation | Add app | `design/HomeEmpty.dc.html` |
| Home | a card per app: name, profile count, number running | Add app, View profiles, Remove | `design/Flow.dc.html` |
| Add app | installed apps, search, support label | Add, Browse for an .exe, Home | `design/AddApp.dc.html` |
| App profiles | a card per profile, Running state | Add profile, Open, Quit, Home | `design/AppProfiles.dc.html` |

`Flow.dc.html` holds all four screens. The other three files open it on one screen.
These files need the Claude Design canvas to render. In a plain browser they
show nothing useful, so read them as layout and style reference.

The prototype does not show Rename, Remove profile, "Last used" or the Quit
confirmation. The current app has them; keep them on the App profiles screen.

## Add app: only installed apps

- List **only apps detected on this computer**. Never show a fixed catalog.
- Look in the Windows uninstall registry keys, Start menu shortcuts and Store packages (`Get-AppxPackage`), for this user and all users.
- List an app only if its executable or package still exists. Skip uninstallers and system components.
- The known-apps table only says how to separate an app that was detected.
- Labels: **Supported** (tested method), **Not tested**, **Added**.
- "Browse for an .exe" covers apps the scan misses.
- If an added app is later uninstalled, keep its profiles and show "Not found" on Home.

The names in the prototype (Claude, Chrome, Brave, Edge) are sample scan results.

## Removing an app

Ask whether to keep or delete its profiles. Never uninstall the app, and never
delete its normal data.

## Style

| Token | Value |
| --- | --- |
| Background | `#0F1015` |
| Card | `#1A1B23` |
| Secondary button | `#24252E` |
| Border | `#2C2E3A` |
| Text / muted | `#F1F1F6` / `#A5A7B8` |
| Primary button | `#4F4AC9` with white text |
| Card button | `#2B2A55` with `#D6D4FF` text |
| Running | `#3FCB8F` on `#17382E` |
| Danger | `#B3261E` |

- Cards: 18 px corners, 20 px padding, 20 px gap, at least 300 px wide.
- Buttons and inputs: 44 px high, 12 px corners.
- Content: at most 1120 px wide, columns fit the window.
