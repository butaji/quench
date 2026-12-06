//! What the general loop dispatches now (`ActiveState`).

use super::*;

/// What the general loop dispatches now: the active program, its context, registers and roots.
#[quench_macros::test_visible]
pub struct ActiveState {
    pub call_roots: Vec<Value>,
    /// The frame index of each root activation this Vm's entry points are running (`call_root`,
    /// `call_eval_closure`), innermost last. Global var paths walk them rather than every frame.
    pub(super) roots: Vec<usize>,
    /// The roots of prepared callbacks' proofs (`CallbackProof::Lane`): each proof's callee,
    /// receiver and argument slots, innermost proof last. Apart from `active_call_roots`, so a
    /// native's own nested call roots (`with_call_roots`) neither drop nor displace them.
    pub(super) prepared_roots: Vec<Value>,
    /// The register file of the frame the general loop dispatches; see `run_general_loop`.
    pub registers: *mut Value,
    /// The staged row the general loop's fast prelude decoded for the instruction it dispatches and
    /// found the frame left: the arm that runs next takes it as declined, rather than decode and try it again.
    pub(super) pending_row: Option<crate::staged::Operation<u64, ()>>,
    /// The step result a staged row stopped the general loop's run with (a return, a raise or a
    /// suspension); the fast prelude takes it as the instruction's step result.
    pub(super) row_stop: Option<Result<StepResult, JsError>>,
    /// The active program's context (`program_contexts`), kept by `set_active_program`: its
    /// cache layout and constants are one load from it.
    pub(super) context: *const ProgramContext,
    /// The active program's field cache entries (`CacheSiteTable::entries_from` of its
    /// `field_base`), re-derived by `refresh_active_field_entries` whenever the active program
    /// changes or the table grows: a site's entry is then one load from it.
    pub(super) field_entries: *const <FieldCache as site_table::SiteEntry>::Stored,
    pub program: ProgramId,
}

impl ActiveState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            call_roots: vec![],
            roots: vec![],
            prepared_roots: vec![],
            registers: std::ptr::null_mut(),
            pending_row: None,
            row_stop: None,
            context: std::ptr::null(),
            field_entries: std::ptr::null(),
            program: ProgramId::MAIN,
        }
    }
}
