//! What a body's entry knows of its function's locals, fixed when the body is published.

use super::*;

/// What a body's entry reads of its function's locals (`BodyRun::locals`).
#[derive(Clone, Copy)]
pub struct BodyLocals {
    /// The locals' address and count (`JsStepDispatch::native_locals`).
    pub locals: *mut Value,
    pub count: usize,
    /// The word of the storage the environment-owned ones live in (`JsStepDispatch::environment_storage`).
    pub environment: u64,
}

/// What a body's entry knows of its function at publish, so a call's entry reads it rather than
/// re-deriving it: the locals a function none of whose records addresses a local reads (none,
/// bound with storage that holds no slot), and none for one that addresses some, which the run
/// resolves from its activation.
#[derive(Clone, Copy)]
pub struct EntryFacts {
    locals: Option<BodyLocals>,
}

impl EntryFacts {
    /// The facts of a function whose records address locals (`CallPlan::addresses_locals`) or not.
    pub fn of(addresses_locals: bool) -> Self {
        Self {
            locals: (!addresses_locals).then(|| BodyLocals {
                locals: std::ptr::null_mut(),
                count: 0,
                environment: crate::heap::absent_environment_storage(),
            }),
        }
    }

    /// The locals the entry binds, known without resolving the running activation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn locals(&self) -> Option<BodyLocals> {
        self.locals
    }
}
