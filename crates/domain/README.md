# domain

Shared types and traits. No files, processes or GPUI, and no dependencies.

- Types: `AppDefinition`, `Profile`, `Catalog`, `FolderName`.
- Traits: `IsolationStrategy`, `ProfileRepository`, `ProfileDirs`,
  `ProcessController`, `InstalledApps`.
- `Catalog` enforces the rules for names, removal and folders.

These are contracts for every crate. Change them only in their own pull request.

Test with `cargo test -p domain`.
