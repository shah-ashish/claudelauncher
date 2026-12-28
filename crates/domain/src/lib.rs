//! Shared types and traits. Every other crate depends on these contracts.

mod app;
mod error;
mod isolation;
mod ports;
mod profile;

pub use app::{AppDefinition, AppId, LaunchTarget, StrategyId};
pub use error::{CatalogError, LaunchError, StopError, StoreError};
pub use isolation::{IsolationStrategy, LaunchSpec, Pid, ProcessInfo};
pub use ports::{InstalledApp, InstalledApps, ProcessController, ProfileDirs, ProfileRepository};
pub use profile::{Catalog, FolderName, Profile, ProfileId, ProfileKind, Timestamp};
