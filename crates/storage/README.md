# storage

Saved data on disk. Depends only on `domain`.

## Public interface
- `JsonRepository` - `ProfileRepository` over one versioned JSON file. Saves through a
  temporary file and keeps the previous version as `.bak`.
- `FsProfileDirs` - `ProfileDirs`. Deletes only folders it moved aside itself.
- `migrate_claude` - copies the old `ClaudeProfiles` data into the new file once.
  The old files and profile folders are left where they are.

## Tests
`cargo test -p storage`. They use temporary folders only.
