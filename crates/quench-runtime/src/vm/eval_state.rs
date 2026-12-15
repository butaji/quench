//! The VM's eval state (`EvalState`).

use super::*;

/// Direct and parameter eval state.
#[derive(Default)]
#[quench_macros::test_visible]
#[derive(Default)]
pub struct EvalState {
    pub direct: bool,
    /// The direct evals running above lane activations (`var_owner::EvalCaller`), innermost last.
    pub callers: Vec<EvalCaller>,
    pub(super) direct_var_program: Option<ProgramId>,
    pub parameter: bool,
    pub(super) script_context: bool,
}
