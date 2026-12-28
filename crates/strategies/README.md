# strategies

One file per way of keeping an app's profiles apart. Depends only on `domain`.
No file or process calls.

## Public interface
- `for_id` - the `IsolationStrategy` saved under an ID, such as `chromium`.
- `Chromium` - `--user-data-dir`, for Electron and Chromium apps.

## Adding a method
Add one file that implements `IsolationStrategy`, then one line in `for_id`.

## Tests
`cargo test -p strategies`
