//! Ways of keeping an app's profiles apart.

mod chromium;
mod paths;

use domain::{IsolationStrategy, StrategyId};

pub use chromium::Chromium;

/// The method saved under this ID, if this version knows it.
pub fn for_id(id: &StrategyId) -> Option<Box<dyn IsolationStrategy>> {
    match id.0.as_str() {
        Chromium::ID => Some(Box::new(Chromium)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strategies_are_found_by_id() {
        assert!(for_id(&StrategyId("chromium".into())).is_some());
        assert!(for_id(&StrategyId("unknown".into())).is_none());
    }
}
