//! The public entry points of the compiled tiers: the amortization predicates, the void-result constant and the direct tier entry types.

use super::*;

/// The constant a void Wasm function returns (see the Wasm lowering).
pub(super) const VOID_RESULT_CONSTANT: usize = 1;

/// Whether a lane body for `body` could amortize an entry (`lane_facts::amortizes_entry`): a
/// loop, a call (which a plan inlines or binds), or length. A short call-free function never
/// gets a body of its own, so claiming it for the tier would only cost it its leaf calls.
pub fn body_may_amortize_in_lane(
    tiers: &Tiers,
    body: &quench_runtime::bytecode::Function,
) -> bool {
    body_may_amortize(tiers, body, tier_policy::body_tier_in_lane(), body.instructions())
}

/// `body_may_amortize_in_lane` for the body of `tier`, whose length that tier must reach.
pub fn body_may_amortize(
    tiers: &Tiers,
    body: &quench_runtime::bytecode::Function,
    tier: crate::compiled::admission::Tier,
    mut instructions: impl Iterator<Item = quench_runtime::bytecode::WideInstruction>,
) -> bool {
    super::lane_facts::EntryWork {
        loop_work: super::lane_facts::LoopWork::of_code(body.loops()),
        calls: instructions.any(quench_runtime::staged::Operation::<u64, ()>::is_plain_call),
        length: body.code.len(),
    }
    .amortizes(tiers, tier)
}

/// Whether native entries of `body` can pay: a loop-free body shorter than an entry's
/// overhead (`JS_TIER_LANE_ENTRY_RECORDS`) runs cheaper in the interpreter at each entry.
pub fn pays_native_entry(body: &quench_runtime::bytecode::Function) -> bool {
    body.code.len() >= JS_TIER_LANE_ENTRY_RECORDS || body.loops()
}

pub use quench_runtime::vm::engine_types::DirectTierEntry;

#[quench_macros::ext(DirectTierEntryOps1)]
impl DirectTierEntry {
    /// Whether the tier retired the artifact.
    pub fn retired(&self) -> bool {
        self.compiled.strong_count() == 0
    }
}
