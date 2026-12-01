//! The public entry points of the compiled tiers: the amortization predicates, the void-result constant and the direct tier entry types.

use super::*;

/// The constant a void Wasm function returns (see the Wasm lowering).
pub(super) const VOID_RESULT_CONSTANT: usize = 1;

/// Whether a lane body for `body` could amortize an entry (`lane_facts::amortizes_entry`): a
/// loop, a call (which a plan inlines or binds), or length. A short call-free function never
/// gets a body of its own, so claiming it for the tier would only cost it its leaf calls.
pub(crate) fn body_may_amortize_in_lane(
    tiers: &Tiers,
    body: &quench_runtime::bytecode::Function,
) -> bool {
    body_may_amortize(tiers, body, tier_policy::body_tier_in_lane())
}

/// `body_may_amortize_in_lane` for the body of `tier`, whose length that tier must reach.
pub(crate) fn body_may_amortize(
    tiers: &Tiers,
    body: &quench_runtime::bytecode::Function,
    tier: crate::compiled::admission::Tier,
) -> bool {
    let calls = body.code.iter().any(|packed| {
        quench_runtime::staged::Operation::<u64, ()>::is_plain_call(body.widened(*packed))
    });
    crate::compiled::lane_facts::entry_repays(
        tiers,
        tier,
        crate::compiled::lane_facts::EntryShape {
            loops: body.loops(),
            calls,
            length: body.code.len(),
        },
    )
}

/// Whether native entries of `body` can pay: a loop-free body shorter than an entry's
/// overhead (`JS_TIER_LANE_ENTRY_RECORDS`) runs cheaper in the interpreter at each entry.
pub(crate) fn pays_native_entry(body: &quench_runtime::bytecode::Function) -> bool {
    body.code.len() >= JS_TIER_LANE_ENTRY_RECORDS || body.loops()
}

pub(crate) use quench_runtime::vm::engine_types::DirectTierEntry;

#[quench_macros::ext(DirectTierEntryOps1)]
impl DirectTierEntry {
    /// Whether the tier retired the artifact.
    pub(crate) fn retired(&self) -> bool {
        self.compiled.strong_count() == 0
    }
}

/// What the JavaScript tier reads of an activation it enters at PC zero: a VM frame's
/// (`Vm::js_tier_frame_entry`) or a frameless lane activation's
/// (`Vm::js_tier_activation_entry`). Either way a native result continues the same
/// activation, so the tier never decides how a function is called.
pub(crate) struct TierEntry {
    pub(super) program: ProgramId,
    pub(super) function: u32,
    /// The activation's parameter registers.
    pub(super) parameters: smallvec::SmallVec<[Value; 8]>,
    /// The function's entry facts, looked up once per entry (`ProgramStore::js_entry_facts`).
    pub(super) facts: Rc<crate::js_compiled::JsEntryFacts>,
}
