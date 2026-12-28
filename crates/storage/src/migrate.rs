//! One-time copy of the Claude-only launcher's data.

use std::{fs, io::ErrorKind, path::Path};

use domain::{
    AppDefinition, AppId, Catalog, CatalogError, FolderName, LaunchTarget, Profile, ProfileId,
    ProfileKind, ProfileRepository, StoreError, StrategyId, Timestamp,
};
use serde::Deserialize;

use crate::JsonRepository;

#[derive(Deserialize)]
struct OldProfile {
    email: String,
    folder: String,
    #[serde(default)]
    last_used: Option<Timestamp>,
}

/// The old file is a list, or a single object if a script wrote it.
#[derive(Deserialize)]
#[serde(untagged)]
enum OldFile {
    Many(Vec<OldProfile>),
    One(OldProfile),
}

/// Creates the new data file from `old_root` (`%APPDATA%\ClaudeProfiles`).
/// Does nothing if the new file already exists or there is nothing to copy.
/// Returns whether it wrote the file. The old files are only read.
pub fn migrate_claude(old_root: &Path, repository: &JsonRepository) -> Result<bool, StoreError> {
    if repository.path().exists() {
        return Ok(false);
    }
    let accounts = read_optional(&old_root.join("accounts.json"))?;
    let main_last_used = read_optional(&old_root.join("main_last_used"))?;
    if accounts.is_none() && main_last_used.is_none() {
        return Ok(false);
    }
    let old = match &accounts {
        Some(text) => {
            let text = text.strip_prefix('\u{feff}').unwrap_or(text);
            serde_json::from_str(text)
                .map_err(|e| StoreError(format!("Could not read saved profiles: {e}")))?
        }
        None => OldFile::Many(Vec::new()),
    };
    let old = match old {
        OldFile::Many(profiles) => profiles,
        OldFile::One(profile) => vec![profile],
    };
    let main_last_used = main_last_used.and_then(|text| text.trim().parse().ok());
    let catalog = build(old_root, old, main_last_used)
        .map_err(|e| StoreError(format!("Could not move saved profiles: {e}")))?;
    repository.save(&catalog)?;
    Ok(true)
}

fn read_optional(path: &Path) -> Result<Option<String>, StoreError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(StoreError(format!(
            "Could not read {}: {error}",
            path.display()
        ))),
    }
}

fn build(
    old_root: &Path,
    old: Vec<OldProfile>,
    main_last_used: Option<Timestamp>,
) -> Result<Catalog, CatalogError> {
    let app = AppId("claude".into());
    let mut catalog = Catalog::default();
    catalog.add_app(AppDefinition::new(
        app.clone(),
        "Claude",
        LaunchTarget::StorePackage("Claude".into()),
        StrategyId("chromium".into()),
        // Profile folders stay where they are, so sign-ins are kept.
        old_root.to_owned(),
    ))?;
    let mut main = Profile::new(
        ProfileId("claude-default".into()),
        app.clone(),
        "Main account",
        ProfileKind::Default,
    )?;
    if let Some(at) = main_last_used {
        main.mark_used(at);
    }
    catalog.add_profile(main)?;

    for old in old {
        let folder = FolderName::new(old.folder)?;
        let base = match old.email.trim() {
            "" => folder.as_str(),
            name => name,
        };
        // The new rules compare names more strictly; number any clash.
        let mut number = 1;
        loop {
            let name = match number {
                1 => base.to_owned(),
                n => format!("{base} ({n})"),
            };
            let mut profile = Profile::new(
                ProfileId(format!("claude-{}", folder.as_str())),
                app.clone(),
                &name,
                ProfileKind::Managed(folder.clone()),
            )?;
            if let Some(at) = old.last_used {
                profile.mark_used(at);
            }
            match catalog.add_profile(profile) {
                Err(CatalogError::DuplicateName) => number += 1,
                result => break result?,
            }
        }
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn names(catalog: &Catalog) -> Vec<String> {
        catalog
            .profiles_of(&AppId("claude".into()))
            .map(|p| p.name().to_owned())
            .collect()
    }

    #[test]
    fn old_data_loads_and_the_old_files_stay() {
        let dir = TestDir::new();
        let old = "\u{feff}[{\"email\":\"a@x.com\",\"folder\":\"1a2b\",\"last_used\":7},\
                   {\"email\":\"Main account\",\"folder\":\"3c4d\"}]";
        fs::write(dir.path().join("accounts.json"), old).unwrap();
        fs::write(dir.path().join("main_last_used"), "9\n").unwrap();
        let repository = JsonRepository::new(dir.path().join("new").join("apps.json"));

        assert_eq!(migrate_claude(dir.path(), &repository), Ok(true));
        let catalog = repository.load().unwrap();
        assert_eq!(
            names(&catalog),
            ["Main account", "a@x.com", "Main account (2)"]
        );
        assert_eq!(catalog.apps()[0].data_root(), dir.path());
        let used: Vec<_> = catalog
            .profiles_of(catalog.apps()[0].id())
            .map(|p| p.last_used())
            .collect();
        assert_eq!(used, [Some(9), Some(7), None]);
        assert_eq!(
            fs::read_to_string(dir.path().join("accounts.json")).unwrap(),
            old
        );
        // It runs only once.
        assert_eq!(migrate_claude(dir.path(), &repository), Ok(false));
    }

    #[test]
    fn a_single_object_is_accepted() {
        let dir = TestDir::new();
        fs::write(
            dir.path().join("accounts.json"),
            r#"{"email":"a","folder":"f"}"#,
        )
        .unwrap();
        let repository = JsonRepository::new(dir.path().join("apps.json"));
        assert_eq!(migrate_claude(dir.path(), &repository), Ok(true));
        assert_eq!(names(&repository.load().unwrap()), ["Main account", "a"]);
    }

    #[test]
    fn bad_data_writes_nothing() {
        let dir = TestDir::new();
        let repository = JsonRepository::new(dir.path().join("apps.json"));
        for bad in ["{", r#"[{"email":"a","folder":"../x"}]"#] {
            fs::write(dir.path().join("accounts.json"), bad).unwrap();
            assert!(migrate_claude(dir.path(), &repository).is_err());
            assert!(!repository.path().exists());
        }
    }

    #[test]
    fn a_new_user_gets_no_file() {
        let dir = TestDir::new();
        let repository = JsonRepository::new(dir.path().join("apps.json"));
        assert_eq!(migrate_claude(dir.path(), &repository), Ok(false));
        assert!(!repository.path().exists());
    }
}
