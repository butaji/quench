//! Loop steps the registers' int32 kinds prove (`int_kinds`): an `i++` back edge over a fixed test of two registers or
//! a register and an int32 constant takes
//! its `PROVEN_STEP` form, at load (`prove_loop_steps`) or when the loop site holding it retires (`retired_step`);
//! and what native code hands back that retires speculative kinds (`native_handed_doubles`).
use super::{
    Handler, Ip, LaneContext, LaneInstruction, LoopSite, Operand, checked_step, int_kinds,
    proven_step_forms,
};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::meaning::{Meaning, means};
use quench_runtime::vm::engine_types::LaneView;

/// The counter of `step` where it is a flagless `i++` in place, and its kind where that is an int32 one.
// HAND-WRITTEN [Meaning IncDec]
// Why: checks the IncDec meaning and the in-place flags by hand to pick the int32 counter of a loop step.
// Delete by: an in-place counter query on the staged row (staged/meaning.rs) should answer this, with the kind from an edge fact.
fn int_counter(
    pc: usize,
    step: WideInstruction,
    kinds: &int_kinds::IntKinds,
) -> Option<(u16, bool)> {
    let in_place = means(step, Meaning::IncDec)
        && step.numeric_local_target().is_none()
        && step.boolean_flag() == Some(false)
        && step.result_flags() == 0
        && step.result_register() == step.register_b();
    if !in_place {
        return None;
    }
    // Only an in-place IncDec names its counter in field B: any other step's B is no register.
    let counter = step.register_b();
    let kind = kinds.of(pc, counter);
    (kind != int_kinds::Kind::Tagged).then_some((counter, kind == int_kinds::Kind::Speculative))
}

/// Gives each `(IncDec, Jump)` back edge over an int32 counter that its target's test compares its `PROVEN_STEP` form; a
/// speculative one joins `speculating` with its checked form. Returns the counters before a backward jump, which a loop
/// site holds and which fuse only once it retires (`retired_step`).
// HAND-WRITTEN [Meaning CompareJump; dispatches per opcode or row]
// Why: matches the CompareJump meaning and the jump target by hand to prove each back edge's counter step.
// Delete by: a loop step fact minted at publish should carry the proven step, so the staged jump row decides it here.
pub(crate) fn prove_loop_steps(
    decoded: &[WideInstruction],
    constants: &[quench_runtime::value::Value],
    records: &mut [LaneInstruction],
    kinds: &int_kinds::IntKinds,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) -> Vec<(u32, u16, bool)> {
    let mut held = Vec::new();
    for head in 0..decoded.len().saturating_sub(1) {
        let Some((counter, speculative)) = int_counter(head, decoded[head], kinds) else {
            continue;
        };
        if quench_runtime::staged::jumps(decoded[head + 1].op())
            && decoded[head + 1].jump_target() <= head as u32 + 1
        {
            if speculative {
                speculating.extend(proven_step_forms().into_iter().map(|(checked, proven)| {
                    (head as u32, proven as *const (), checked as *const ())
                }));
            }
            held.push((head as u32, counter, speculative));
        }
        prove_counter_step(
            head,
            counter,
            speculative,
            decoded,
            records,
            constants,
            speculating,
        );
    }
    held
}

/// Fuses the back edge at `head` into its proven step form where the jump's test at its target
/// compares the same counter; a speculative counter joins `speculating` with its checked form.
fn prove_counter_step(
    head: usize,
    counter: u16,
    speculative: bool,
    decoded: &[WideInstruction],
    records: &mut [LaneInstruction],
    constants: &[quench_runtime::value::Value],
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    let record = std::mem::size_of::<LaneInstruction>() as isize;
    let Some((checked, proven)) = checked_step(records[head].handler) else {
        return;
    };
    let Ok(target) = usize::try_from((head + 1) as isize + records[head + 1].jump() / record)
    else {
        return;
    };
    if !decoded
        .get(target)
        .is_some_and(|&test| means(test, Meaning::CompareJump))
        || Operand(records[target].b).register_index() != Some(counter)
    {
        return;
    }
    let Some(word) = super::lane_frame::proven_step_word(&records[target], constants) else {
        return;
    };
    if speculative {
        speculating.push((head as u32, proven as *const (), checked as *const ()));
    }
    records[head].mode |= word;
    records[head].handler = proven as *const ();
}

/// The view of `site`'s function, where it has one.
fn site_view(cx: *mut LaneContext, site: &LoopSite) -> Option<&'static LaneView> {
    // SAFETY: the program's views outlive the lane run.
    unsafe { &*(*cx).views }
        .get(site.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
}

/// `fused`, the step retiring `site` gives its `update` record, in its proven form where the loader held that counter
/// (`prove_loop_steps`, a speculative one while speculation stands) and the loop's `test` compares it.
pub(crate) fn retired_step(
    cx: *mut LaneContext,
    site: &LoopSite,
    update: Ip,
    test: &LaneInstruction,
    fused: Handler,
) -> Handler {
    let Some(view) = site_view(cx, site) else {
        return fused;
    };
    let Some((_, proven)) = checked_step(fused as *const ()) else {
        return fused;
    };
    // SAFETY: the update is a record of the view.
    let Ok(pc) = u32::try_from(unsafe { crate::dispatch_fast::pc_in_view(view.records(), update) })
    else {
        return fused;
    };
    let proved = view
        .proven_counters
        .iter()
        .any(|&(at, counter, speculative)| {
            at == pc
                && (!speculative || int_kinds::speculation_allowed())
                && Operand(test.b).register_index() == Some(counter)
        });
    // SAFETY: the context's constants are the running program's.
    let Some(word) = proved
        .then(|| super::lane_frame::proven_step_word(test, unsafe { &*(*cx).constants }))
        .flatten()
    else {
        return fused;
    };
    // SAFETY: the update is a record of the running view, on this thread; the caller requickens it with the result.
    unsafe { (*update.cast_mut()).mode |= word };
    proven
}

/// Whether `site`'s native code, ending at `exit`, handed back doubles (`admission::retire_after_native`): native frames it
/// left, or, short of a return, a register its view reads as `Speculative` that no longer holds an int32.
pub(crate) fn native_handed_doubles(
    cx: *mut LaneContext,
    site: &LoopSite,
    exit: crate::compiled::LaneExit,
    holds_int: impl Fn(u16) -> bool,
) -> bool {
    let stands = || {
        site_view(cx, site).is_some_and(|view| {
            view.speculative_registers
                .iter()
                .all(|register| holds_int(*register))
        })
    };
    (!matches!(exit, crate::compiled::LaneExit::Returned { .. }) && !stands())
        || super::native_frames::left_native_frames(cx)
}
