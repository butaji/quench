//! The back-edge poll every specializing tier shares: one load of the interrupt flag and one
//! guard. The interpreter has no poll of its own (its loop checks run in the host's dispatch),
//! so only a specializing stage calls these rows.

use super::Stage;
use super::region::Region;

/// Polls the interrupt flag that `attention` addresses (the call context's pointer to the flag
/// byte): one byte load, zero-extended, and one guard that continues where the flag is clear and
/// leaves at `miss` where it is set. Any work after an interrupted edge belongs on the `miss` path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn back_edge_poll<S: Stage>(stage: &mut S, attention: S::Word, miss: S::Miss) -> Option<()> {
    let requested = stage.load_attention(attention);
    let clear = stage.eq_imm(requested, 0u64);
    stage.guard(clear, miss)
}

/// The activation binds its flag once. Resolve that binding at the
/// safepoint so nested runs and resumed frames poll their own owner.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn context_poll<S: Stage>(stage: &mut S, flag_slot: S::Word, miss: S::Miss) -> Option<()> {
    let flag = stage.load_u64(Region::Dispatch.mutable(), flag_slot, 0);
    back_edge_poll(stage, flag, miss)
}
