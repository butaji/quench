//! The direct rows of a call chain: the call record each one reads and the row that calls the callee by its entry.

use super::*;
use quench_runtime::vm::pinned::Pinned;

/// The call record of a direct call of `facts` at `shape`, with its arguments' places and proven Numbers.
fn direct_record(
    shape: &CallShape,
    facts: &DirectFacts,
    arguments: [u8; PLACED_ARGUMENTS],
    proven_args: u64,
) -> Pinned<CallRecord> {
    // The callee's plain header: a native frame (NATIVE, as the u-jit's `push_native` writes it) of `argc`
    // arguments in the callee's function, which `native_frames::link_header` links by its descriptor.
    let packed =
        u64::from(facts.function) | PLAIN_FLAG | NATIVE_FLAG | ((shape.argc as u64) << ARGC_SHIFT);
    Pinned::new(CallRecord {
        proven_args,
        callee: facts.callee,
        cell: facts.cell as u64,
        call: facts.call,
        caller_base: facts.caller_base,
        packed,
        captures: facts.captures,
        global_this: facts.global_this.unwrap_or_default(),
        callee_register: shape.callee.raw(),
        this_register: shape.this.raw(),
        args_register: shape.window.raw(),
        result_register: shape.result.raw(),
        argument_places: arguments,
        descriptor: facts.descriptor,
        env: facts.env,
        capture: facts.capture,
    })
}

/// The direct row and the record it reads, whose address is its hole 0. `arguments` is the place each leading
/// argument is passed from (`argument_places`).
#[quench_macros::test_visible]
pub(super) fn direct_part(
    shape: &CallShape,
    facts: &DirectFacts,
    arguments: [u8; PLACED_ARGUMENTS],
    proven_args: u64,
) -> Result<(CallPart, Pinned<CallRecord>), Refusal> {
    let record = direct_record(shape, facts, arguments, proven_args);
    let argc = u8::try_from(shape.argc).map_err(|_| Refusal::Layout)?;
    let this = if facts.lexical {
        ThisRow::Lexical
    } else if facts.global_this.is_some() {
        ThisRow::Sloppy
    } else {
        ThisRow::Strict
    };
    let pinned = arguments.iter().any(|&place| place != Place::Mem.code());
    let stencil = call::stencil(CallRow::Direct {
        argc,
        this,
        checked: !facts.held,
        pinned,
    }).map_err(|_| Refusal::Unlowered(None))?;
    let mut holes = [0; HOLES];
    holes[DirectHole::Record as usize] = std::ptr::from_ref(&*record).addr() as u64;
    holes[DirectHole::CallPc as usize] = u64::from(shape.call_pc);
    Ok((part(stencil, holes, vec![HoleKind::Status]), record))
}
