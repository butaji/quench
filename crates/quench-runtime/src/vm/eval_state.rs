//! The VM's eval state (`EvalState`).

use super::*;

/// Direct and parameter eval state.
#[quench_macros::test_visible]
pub struct EvalState {
    pub direct: bool,
    /// The direct evals running above lane activations (`var_owner::EvalCaller`), innermost last.
    pub callers: Vec<EvalCaller>,
    pub(super) direct_var_program: Option<ProgramId>,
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
            parameter: false,
            script_context: false,
        }
    }
}
