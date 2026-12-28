//! JSON files, profile folders and migration from the old launcher.

mod data_dirs;
mod migrate;
mod repository;
#[cfg(test)]
mod test_dir;

pub use data_dirs::FsProfileDirs;
pub use migrate::migrate_claude;
pub use repository::JsonRepository;
