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
    // A keyed record keeps its protocol row (its miss the general step) until a proof names it: neither
    // the read nor the store has a plain row of its own in the lane, so this is where their proved rows
    // are installed.
    let proved: [(Handler, Handler); 2] = [
        (element_protocol_row(true), generated_row!(ELEMENT_READ, ACC_NONE, FLAG_SET)),
        (element_protocol_row(false), generated_row!(ELEMENT_WRITE, ACC_NONE, FLAG_SET)),
    ];
    proved
        .into_iter()
        .find_map(|(protocol, row)| (protocol as *const () == handler).then_some(row))
}

/// The span a proved element row reads or stores through (`ElementFrame::proved_view`): the proof in
/// `register`'s slot, made on the access where the slot does not yet prove `base` (`proved_span`);
/// `None` where `base` is no array the lane proves, or one the run settled as a double backing
/// (`ArrayStorageProofs::declines`), which proves nothing again.
///
/// # Safety
/// `context` is the running lane context, live for the row.
#[inline(always)]
pub(crate) unsafe fn proof_span(
    context: *mut u8,
    register: u16,
    base: Value,
    writable: bool,
) -> Option<(std::ptr::NonNull<Value>, usize, u8)> {
    // SAFETY: the context's proofs are the running lane's, live for the run.
    let proofs = unsafe { &(*context.cast::<LaneContext>()).proofs };
    if let Some(span) = proofs.span(register, base, writable) {
        return Some(span);
    }
    if proofs.declines(register, base) {
        return None;
    }
    // SAFETY: as above.
    unsafe { proved_span(context, register, base, writable) }
}

/// `proof_span` where the slot does not prove `base`: proves it (`Vm::prove_array_storage`), out of
/// line, as a loop's first access to an array does once per run.
///
/// # Safety
/// As `proof_span`.
#[cold]
#[inline(never)]
unsafe fn proved_span(
    context: *mut u8,
    register: u16,
    base: Value,
    writable: bool,
) -> Option<(std::ptr::NonNull<Value>, usize, u8)> {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the context's proofs and its VM are distinct, both live for the run.
    let (proofs, vm) = unsafe { (&mut (*cx).proofs, vm(cx)) };
    // A slot that proves `base` already proves no in-place store of it: nothing to prove again.
    if proofs.holds(register, base) || !vm.prove_array_storage(proofs, register, base) {
        return None;
    }
    proofs.span(register, base, writable)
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
