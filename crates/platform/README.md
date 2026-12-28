# platform

All Windows calls: finding Store packages, listing, starting and stopping processes.
Depends only on `domain`.

## Public interface
- `WindowsProcesses` - implements `ProcessController`.

`resolve` remembers a package's location, so it is cheap to call during scans.
`start` looks the package up again, because an app update moves it. Both can run
PowerShell, so call them off the UI thread.

A Store app's normal profile is started through Explorer, so the returned process
ID is Explorer's helper and not the app's. Use `list` to find the app.

## Tests
`cargo test -p platform`. The start and stop test runs on Windows only.
