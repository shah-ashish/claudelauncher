//! Comparing Windows paths as text, so the rules can be tested anywhere.

use std::path::Path;

/// Lower case, backslashes, no quotes or trailing separator.
pub fn normalize(path: &str) -> String {
    path.trim_matches('"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn same_folder(a: &str, b: &Path) -> bool {
    normalize(a) == normalize(&b.to_string_lossy())
}

/// Whether two paths are the same program. A Store app's folder has its version
/// in the name, and an older version can still be running after an update.
pub fn same_program(a: &Path, b: &Path) -> bool {
    let a = normalize(&a.to_string_lossy());
    let b = normalize(&b.to_string_lossy());
    a == b || matches!((store_key(&a), store_key(&b)), (Some(x), Some(y)) if x == y)
}

/// The package name, publisher and file of a path under `WindowsApps`, leaving
/// out the version. Folders are named `Name_Version_Arch__Publisher`.
fn store_key(path: &str) -> Option<(&str, &str, &str)> {
    let (_, rest) = path.split_once("\\windowsapps\\")?;
    let (folder, file) = rest.split_once('\\')?;
    let (name, _) = folder.split_once('_')?;
    let (_, publisher) = folder.rsplit_once('_')?;
    Some((name, publisher, file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_apps_match_across_versions_only() {
        let exe = |folder: &str, file: &str| {
            format!("C:\\Program Files\\WindowsApps\\{folder}\\app\\{file}")
        };
        let same = |a: String, b: String| same_program(Path::new(&a), Path::new(&b));
        let old = exe("Claude_1.0.0.0_x64__abc", "Claude.exe");
        assert!(same(
            old.clone(),
            exe("Claude_2.0.0.0_x64__abc", "claude.exe")
        ));
        assert!(!same(
            old.clone(),
            exe("Other_1.0.0.0_x64__abc", "Claude.exe")
        ));
        assert!(!same(
            old.clone(),
            exe("Claude_1.0.0.0_x64__zzz", "Claude.exe")
        ));
        assert!(!same(
            old.clone(),
            exe("Claude_1.0.0.0_x64__abc", "helper.exe")
        ));
        assert!(!same(old, "C:\\Users\\a\\.local\\bin\\claude.exe".into()));
    }
}
