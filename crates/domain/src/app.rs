use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StrategyId(pub String);

/// How an app is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchTarget {
    Executable(PathBuf),
    /// A Microsoft Store package, by name.
    StorePackage(String),
}

/// An app the user has added to the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDefinition {
    id: AppId,
    name: String,
    target: LaunchTarget,
    strategy: StrategyId,
    data_root: PathBuf,
}

impl AppDefinition {
    pub fn new(
        id: AppId,
        name: impl Into<String>,
        target: LaunchTarget,
        strategy: StrategyId,
        data_root: PathBuf,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            target,
            strategy,
            data_root,
        }
    }

    pub fn id(&self) -> &AppId {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn target(&self) -> &LaunchTarget {
        &self.target
    }

    pub fn strategy(&self) -> &StrategyId {
        &self.strategy
    }

    /// The folder that holds this app's managed profiles.
    pub fn data_root(&self) -> &Path {
        &self.data_root
    }
}
