//! The VM's eval state (`EvalState`).

use super::*;

/// Direct and parameter eval state and the dynamic-function budget.
#[quench_macros::test_visible]
pub struct EvalState {
    pub direct: bool,
    /// The direct evals running above lane activations (`var_owner::EvalCaller`), innermost last.
    pub callers: Vec<EvalCaller>,
    pub(super) direct_var_program: Option<ProgramId>,
    /// The Function-constructor programs this VM may still offer the host's compile cache
    /// (`DYNAMIC_FUNCTIONS_KEPT`).
    pub(super) dynamic_functions_to_keep: u16,
    pub parameter: bool,
    pub(super) script_context: bool,
}

impl EvalState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            direct: false,
            callers: Vec::new(),
            direct_var_program: None,
            dynamic_functions_to_keep: super::error::DYNAMIC_FUNCTIONS_KEPT,
            parameter: false,
            script_context: false,
        }
    }
}
