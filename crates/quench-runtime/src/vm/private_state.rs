//! The VM's private-name homes and classes (`PrivateState`).

use super::*;

/// Private names' homes and the classes that own them.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct PrivateState {
    /// Lane private-name sites' homes (`private_site_home`).
    pub site_homes: private_site_home::PrivateSiteHomes,
    /// The classes evaluated once and the private names they own, whose sites each meet one
    /// home for good, so a receiver shape alone proves the brand (`Vm::note_class_evaluation`).
    pub classes: private_site_home::PrivateClasses,
    /// Private-name home objects found by `private_name_home`, kept while their starting
    /// environment is live.
    pub(super) homes: FxHashMap<PrivateHomeKey, Value>,
}
