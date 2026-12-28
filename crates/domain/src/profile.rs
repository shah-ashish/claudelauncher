use std::path::{Component, Path};

use crate::{AppDefinition, AppId, CatalogError};

/// Seconds since 1970.
pub type Timestamp = u64;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileId(pub String);

/// A single folder name that cannot point outside its parent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FolderName(String);

impl FolderName {
    pub fn new(name: impl Into<String>) -> Result<Self, CatalogError> {
        let name = name.into();
        let mut parts = Path::new(&name).components();
        let single = matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(part)), None) if part == name.as_str()
        );
        // Backslash and colon are checked by hand so the rule is the same on
        // every system.
        if single && !name.contains(['\\', '/', ':']) {
            Ok(Self(name))
        } else {
            Err(CatalogError::InvalidFolder)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileKind {
    /// The app's own normal profile. The launcher does not own its data.
    Default,
    /// A profile with a folder created by the launcher.
    Managed(FolderName),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    id: ProfileId,
    app: AppId,
    name: String,
    kind: ProfileKind,
    last_used: Option<Timestamp>,
}

impl Profile {
    pub fn new(
        id: ProfileId,
        app: AppId,
        name: &str,
        kind: ProfileKind,
    ) -> Result<Self, CatalogError> {
        Ok(Self {
            id,
            app,
            name: clean_name(name)?,
            kind,
            last_used: None,
        })
    }

    pub fn id(&self) -> &ProfileId {
        &self.id
    }

    pub fn app(&self) -> &AppId {
        &self.app
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> &ProfileKind {
        &self.kind
    }

    pub fn last_used(&self) -> Option<Timestamp> {
        self.last_used
    }

    pub fn mark_used(&mut self, at: Timestamp) {
        self.last_used = Some(at);
    }
}

fn clean_name(name: &str) -> Result<String, CatalogError> {
    match name.trim() {
        "" => Err(CatalogError::EmptyName),
        name => Ok(name.to_owned()),
    }
}

/// All added apps and their profiles. Its methods keep the rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    apps: Vec<AppDefinition>,
    profiles: Vec<Profile>,
}

impl Catalog {
    pub fn apps(&self) -> &[AppDefinition] {
        &self.apps
    }

    pub fn profiles_of<'a>(&'a self, app: &'a AppId) -> impl Iterator<Item = &'a Profile> {
        self.profiles.iter().filter(move |p| p.app == *app)
    }

    pub fn add_app(&mut self, app: AppDefinition) -> Result<(), CatalogError> {
        if self.apps.iter().any(|a| a.id() == app.id()) {
            return Err(CatalogError::DuplicateId);
        }
        self.apps.push(app);
        Ok(())
    }

    /// Removes the app and returns its profiles, so the caller can decide what
    /// to do with their data.
    pub fn remove_app(&mut self, id: &AppId) -> Result<Vec<Profile>, CatalogError> {
        let index = self
            .apps
            .iter()
            .position(|a| a.id() == id)
            .ok_or(CatalogError::UnknownApp)?;
        self.apps.remove(index);
        let (removed, kept) = std::mem::take(&mut self.profiles)
            .into_iter()
            .partition(|p| p.app == *id);
        self.profiles = kept;
        Ok(removed)
    }

    pub fn add_profile(&mut self, profile: Profile) -> Result<(), CatalogError> {
        if !self.apps.iter().any(|a| a.id() == &profile.app) {
            return Err(CatalogError::UnknownApp);
        }
        if self.profiles.iter().any(|p| p.id == profile.id) {
            return Err(CatalogError::DuplicateId);
        }
        if self.name_taken(&profile.app, &profile.name, None) {
            return Err(CatalogError::DuplicateName);
        }
        self.profiles.push(profile);
        Ok(())
    }

    pub fn rename_profile(&mut self, id: &ProfileId, name: &str) -> Result<(), CatalogError> {
        let name = clean_name(name)?;
        let index = self.index_of(id)?;
        if self.name_taken(&self.profiles[index].app, &name, Some(id)) {
            return Err(CatalogError::DuplicateName);
        }
        self.profiles[index].name = name;
        Ok(())
    }

    pub fn remove_profile(&mut self, id: &ProfileId) -> Result<Profile, CatalogError> {
        let index = self.index_of(id)?;
        if self.profiles[index].kind == ProfileKind::Default {
            return Err(CatalogError::DefaultProfile);
        }
        Ok(self.profiles.remove(index))
    }

    fn index_of(&self, id: &ProfileId) -> Result<usize, CatalogError> {
        self.profiles
            .iter()
            .position(|p| p.id == *id)
            .ok_or(CatalogError::UnknownProfile)
    }

    fn name_taken(&self, app: &AppId, name: &str, except: Option<&ProfileId>) -> bool {
        let name = name.to_lowercase();
        self.profiles
            .iter()
            .any(|p| p.app == *app && Some(&p.id) != except && p.name.to_lowercase() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LaunchTarget, StrategyId};

    fn catalog() -> Catalog {
        let mut catalog = Catalog::default();
        let app = AppDefinition::new(
            AppId("claude".into()),
            "Claude",
            LaunchTarget::StorePackage("Claude".into()),
            StrategyId("chromium".into()),
            "data".into(),
        );
        catalog.add_app(app).unwrap();
        catalog
    }

    fn profile(id: &str, name: &str, kind: ProfileKind) -> Profile {
        Profile::new(ProfileId(id.into()), AppId("claude".into()), name, kind).unwrap()
    }

    fn managed(folder: &str) -> ProfileKind {
        ProfileKind::Managed(FolderName::new(folder).unwrap())
    }

    #[test]
    fn folder_names_cannot_leave_the_data_root() {
        for bad in ["", ".", "..", "a/b", "a\\b", "C:", "/tmp", "a/"] {
            assert!(FolderName::new(bad).is_err(), "{bad:?} was accepted");
        }
        assert_eq!(FolderName::new("5717baa6").unwrap().as_str(), "5717baa6");
    }

    #[test]
    fn names_are_unique_within_an_app_ignoring_case() {
        let mut catalog = catalog();
        catalog
            .add_profile(profile("1", "Work", managed("a")))
            .unwrap();
        let copy = profile("2", " work ", managed("b"));
        assert_eq!(catalog.add_profile(copy), Err(CatalogError::DuplicateName));
        // Renaming a profile to its own name with other capitals is fine.
        assert_eq!(
            catalog.rename_profile(&ProfileId("1".into()), "WORK"),
            Ok(())
        );
        assert_eq!(
            catalog.rename_profile(&ProfileId("1".into()), "  "),
            Err(CatalogError::EmptyName)
        );
    }

    #[test]
    fn the_default_profile_cannot_be_removed() {
        let mut catalog = catalog();
        catalog
            .add_profile(profile("main", "Main account", ProfileKind::Default))
            .unwrap();
        assert_eq!(
            catalog.remove_profile(&ProfileId("main".into())),
            Err(CatalogError::DefaultProfile)
        );
    }

    #[test]
    fn removing_an_app_returns_its_profiles() {
        let mut catalog = catalog();
        catalog
            .add_profile(profile("1", "Work", managed("a")))
            .unwrap();
        let removed = catalog.remove_app(&AppId("claude".into())).unwrap();
        assert_eq!(removed.len(), 1);
        assert!(catalog.apps().is_empty());
    }
}
