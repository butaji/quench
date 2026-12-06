//! The VM's dynamic scope state (`ScopeState`).

use super::*;

/// Dynamic scope state: `with` objects and what lane reads of names past an eval rely on.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct ScopeState {
    /// Set by the first `with` entry and never cleared: `Native::WithEnter` is
    /// the only source of with objects, so until it runs no environment
    /// carries any.
    pub with_entered: bool,
    /// What lane reads of names past an eval's scope rely on (`name_scope`).
    pub names: name_scope::DynamicScopeNames,
}
