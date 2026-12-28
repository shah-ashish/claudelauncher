use std::{
    ffi::OsString,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use domain::{
    AppDefinition, AppId, Catalog, FolderName, LaunchTarget, Profile, ProfileId, ProfileKind,
    ProfileRepository, StoreError, StrategyId, Timestamp,
};
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct FileData {
    version: u32,
    apps: Vec<AppData>,
}

#[derive(Serialize, Deserialize)]
struct AppData {
    id: String,
    name: String,
    target: TargetData,
    strategy: String,
    data_root: PathBuf,
    profiles: Vec<ProfileData>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TargetData {
    Executable(PathBuf),
    StorePackage(String),
}

#[derive(Serialize, Deserialize)]
struct ProfileData {
    id: String,
    name: String,
    /// Absent for the app's normal profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_used: Option<Timestamp>,
}

/// The catalog in one JSON file.
pub struct JsonRepository {
    path: PathBuf,
}

impl JsonRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(self.path.as_os_str());
        name.push(suffix);
        name.into()
    }
}

impl ProfileRepository for JsonRepository {
    /// A missing file is an empty catalog. An unreadable one is an error, so
    /// that nobody saves over it.
    fn load(&self) -> Result<Catalog, StoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Catalog::default()),
            Err(error) => return Err(failed("read", &self.path, error)),
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let data: FileData =
            serde_json::from_str(text).map_err(|e| failed("read", &self.path, e))?;
        if data.version != VERSION {
            return Err(failed(
                "read",
                &self.path,
                format!("unsupported version {}", data.version),
            ));
        }
        to_catalog(data).map_err(|e| failed("read", &self.path, e))
    }

    fn save(&self, catalog: &Catalog) -> Result<(), StoreError> {
        let json = serde_json::to_string_pretty(&to_file(catalog))
            .map_err(|e| failed("save", &self.path, e))?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| failed("save", &self.path, e))?;
        }
        if self.path.exists() {
            fs::copy(&self.path, self.sibling(".bak"))
                .map_err(|e| failed("back up", &self.path, e))?;
        }
        let temp = self.sibling(".tmp");
        fs::File::create(&temp)
            .and_then(|mut file| {
                file.write_all(json.as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temp, &self.path))
            .map_err(|e| failed("save", &self.path, e))
    }
}

fn failed(action: &str, path: &Path, error: impl std::fmt::Display) -> StoreError {
    StoreError(format!("Could not {action} {}: {error}", path.display()))
}

fn to_catalog(data: FileData) -> Result<Catalog, domain::CatalogError> {
    let mut catalog = Catalog::default();
    for app in data.apps {
        let id = AppId(app.id);
        let target = match app.target {
            TargetData::Executable(path) => LaunchTarget::Executable(path),
            TargetData::StorePackage(name) => LaunchTarget::StorePackage(name),
        };
        catalog.add_app(AppDefinition::new(
            id.clone(),
            app.name,
            target,
            StrategyId(app.strategy),
            app.data_root,
        ))?;
        for data in app.profiles {
            let kind = match data.folder {
                Some(folder) => ProfileKind::Managed(FolderName::new(folder)?),
                None => ProfileKind::Default,
            };
            let mut profile = Profile::new(ProfileId(data.id), id.clone(), &data.name, kind)?;
            if let Some(at) = data.last_used {
                profile.mark_used(at);
            }
            catalog.add_profile(profile)?;
        }
    }
    Ok(catalog)
}

fn to_file(catalog: &Catalog) -> FileData {
    let apps = catalog
        .apps()
        .iter()
        .map(|app| AppData {
            id: app.id().0.clone(),
            name: app.name().to_owned(),
            target: match app.target() {
                LaunchTarget::Executable(path) => TargetData::Executable(path.clone()),
                LaunchTarget::StorePackage(name) => TargetData::StorePackage(name.clone()),
            },
            strategy: app.strategy().0.clone(),
            data_root: app.data_root().to_owned(),
            profiles: catalog
                .profiles_of(app.id())
                .map(|profile| ProfileData {
                    id: profile.id().0.clone(),
                    name: profile.name().to_owned(),
                    folder: match profile.kind() {
                        ProfileKind::Default => None,
                        ProfileKind::Managed(folder) => Some(folder.as_str().to_owned()),
                    },
                    last_used: profile.last_used(),
                })
                .collect(),
        })
        .collect();
    FileData {
        version: VERSION,
        apps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn sample() -> Catalog {
        let mut catalog = Catalog::default();
        let id = AppId("chrome".into());
        catalog
            .add_app(AppDefinition::new(
                id.clone(),
                "Chrome",
                LaunchTarget::Executable("C:/chrome.exe".into()),
                StrategyId("chromium".into()),
                "data".into(),
            ))
            .unwrap();
        let mut work = Profile::new(
            ProfileId("1".into()),
            id,
            "Work",
            ProfileKind::Managed(FolderName::new("abc").unwrap()),
        )
        .unwrap();
        work.mark_used(42);
        catalog.add_profile(work).unwrap();
        catalog
    }

    #[test]
    fn saved_data_loads_back_the_same() {
        let dir = TestDir::new();
        let repository = JsonRepository::new(dir.path().join("new").join("apps.json"));
        assert_eq!(repository.load().unwrap(), Catalog::default());
        repository.save(&sample()).unwrap();
        assert_eq!(repository.load().unwrap(), sample());
    }

    #[test]
    fn saving_keeps_the_previous_version() {
        let dir = TestDir::new();
        let repository = JsonRepository::new(dir.path().join("apps.json"));
        repository.save(&sample()).unwrap();
        repository.save(&Catalog::default()).unwrap();
        let backup = JsonRepository::new(dir.path().join("apps.json.bak"));
        assert_eq!(backup.load().unwrap(), sample());
        assert!(!dir.path().join("apps.json.tmp").exists());
    }

    #[test]
    fn damaged_and_newer_files_are_errors() {
        let dir = TestDir::new();
        let repository = JsonRepository::new(dir.path().join("apps.json"));
        for text in ["{", r#"{"version":2,"apps":[]}"#] {
            fs::write(repository.path(), text).unwrap();
            assert!(repository.load().is_err(), "{text} was accepted");
        }
    }
}
