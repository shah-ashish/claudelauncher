use std::fmt;

/// A change to the catalog that is not allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    EmptyName,
    DuplicateName,
    DuplicateId,
    UnknownApp,
    UnknownProfile,
    /// The app's normal profile can never be removed.
    DefaultProfile,
    InvalidFolder,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyName => "Enter a name.",
            Self::DuplicateName => "That profile is already in the list.",
            Self::DuplicateId => "That entry already exists.",
            Self::UnknownApp => "That app is not in the list.",
            Self::UnknownProfile => "That profile is not in the list.",
            Self::DefaultProfile => "The normal profile cannot be removed.",
            Self::InvalidFolder => "This profile has an invalid data folder.",
        })
    }
}

impl std::error::Error for CatalogError {}

macro_rules! message_error {
    ($($(#[$doc:meta])* $name:ident),+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name(pub String);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl std::error::Error for $name {}
    )+};
}

message_error!(
    /// Reading or writing saved data failed.
    StoreError,
    /// An app could not be found or started.
    LaunchError,
    /// A process could not be stopped.
    StopError
);
