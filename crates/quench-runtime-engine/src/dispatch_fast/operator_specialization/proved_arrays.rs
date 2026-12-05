//! The proved element rows of `operator_specialization`: an element read or store whose base the
//! innermost loop proves reaches its array storage through the proof, not through a decode.
use super::*;

/// The proved row of the element record running `handler` (`specialize_proved_arrays`): the row of
/// the same opcode with `FLAG_SET`, which reads or replaces its base's element through the proof of
/// the array's storage (`proof_span`) and runs its own full check where that declines.
pub(crate) fn proved_row(handler: *const ()) -> Option<Handler> {
    if plain_row::<ELEMENT_READ>(handler) {
        return Some(generated_row!(ELEMENT_READ, ACC_NONE, FLAG_SET));
    }
    // A store keeps its generic record (`set_index_miss`) until a proof names it: the keyed store
    // has no row of its own in the lane, so this is the one place a store's row is installed.
    if handler
        == protocol_row!(ELEMENT_WRITE, ACC_NONE, {
            protocol_family::ELEMENT | protocol_misses::element::SET_INDEX as u16
        }) as Handler as *const ()
    {
        return Some(generated_row!(ELEMENT_WRITE, ACC_NONE, FLAG_SET));
    }
    None
}

/// The span of the array a proved element row (`proved_row`) reads or stores through the proof of its
/// base register's slot (`ArrayStorageProofs::read_span`, `write_span`), proving the array first where
/// the slot holds another. `None` where the array takes the row's own check instead.
///
/// # Safety
/// `context` is the running lane context of `H`, live for the row.
pub(crate) unsafe fn proof_span(
    context: *mut u8,
    register: u16,
    base: Value,
    writable: bool,
) -> Option<(std::ptr::NonNull<Value>, usize)> {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the context's proofs and its VM are distinct, both live for the run.
    let (proofs, vm) = unsafe { (&mut (*cx).proofs, vm(cx)) };
    if !proofs.holds(register, base) && !vm.prove_array_storage(proofs, register, base) {
        return None;
    }
    if writable {
        proofs.write_span(register, base)
    } else {
        proofs.read_span(register, base)
    }
}

/// Gives each element read and store whose register base its innermost loop does not
/// redefine the proved row (`proved_row`), which reaches the element through the
/// run's proof of the array's storage (`ArrayStorageProofs`) instead of decoding the array:
/// the loop proves the array once, at its first access, and each access after checks only
/// that its slot still proves the base. A base whose proof slot another such base of the
/// same loop takes keeps its record, as their accesses would evict each other's proofs.
/// V8-v7 NavierStokes, whose `lin_solve` row loop reads four elements and stores one each
/// iteration: 795.3 -> 717.4 instructions per element stored, Callgrind, no-JIT static
/// production build, compile cache and startup snapshot off, x86_64 4 vCPU, 2026-11-01;
/// Crypto -4.7% instructions at fixed iterations, the other six within +0.06%.
///
/// The proofs alone decide soundness, whatever control flow does: a base the loop
/// redefines through a definition `defined_register` does not report only misses its
/// proof, and its record takes the generic one. Aggregate profiles count each generic
/// store, so they keep the generic records.
pub(crate) fn specialize_proved_arrays(
    decoded: &[WideInstruction],
    records: &mut [LaneInstruction],
) {
    if cfg!(feature = "profile-aggregate") {
        return;
    }
    let loops = loop_ranges(decoded);
    let candidates = proved_candidates(decoded, records, &loops);
    for &(pc, proved, base, index) in &candidates {
        let slot = quench_runtime::tier_surface::ArrayStorageProofs::slot(base);
        let shared = candidates.iter().any(|&(_, _, other, other_index)| {
            other_index == index
                && other != base
                && quench_runtime::tier_surface::ArrayStorageProofs::slot(other) == slot
        });
        if !shared {
            records[pc].handler = proved as *const ();
        }
    }
}

/// The loop bodies of `decoded`: the ranges from a backward jump's target to the jump.
fn loop_ranges(decoded: &[WideInstruction]) -> Vec<std::ops::RangeInclusive<usize>> {
    decoded
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            instruction.op().immediate_role() == ImmediateRole::JumpTarget
                && instruction.imm() as usize <= *pc
        })
        .map(|(pc, instruction)| instruction.imm() as usize..=pc)
        .collect()
}

/// The candidates of `specialize_proved_arrays`: where no instruction of a record's innermost loop defines its
/// base register.
fn proved_candidates(
    decoded: &[WideInstruction],
    records: &[LaneInstruction],
    loops: &[std::ops::RangeInclusive<usize>],
) -> Vec<(usize, Handler, u16, usize)> {
    // Each candidate: its record, proved row, base register and innermost loop.
    (0..records.len())
        .filter_map(|pc| {
            let proved = proved_row(records[pc].handler)?;
            let base = records[pc].b;
            let (index, _) = loops
                .iter()
                .enumerate()
                .filter(|(_, body)| body.contains(&pc))
                .min_by_key(|(_, body)| body.end() - body.start())?;
            decoded[loops[index].clone()]
                .iter()
                .all(|instruction| instruction.defined_register() != Some(base))
                .then_some((pc, proved, base, index))
        })
        .collect()
}
