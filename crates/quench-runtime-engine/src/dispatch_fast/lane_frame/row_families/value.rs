//! The frames of the value, generic, literal, Wasm and local rows (`row_frame_of`'s later families).

use super::*;

/// A value row may read `this` (the context word, else the frame's, `this_in_lane`, read lazily), and a
/// capture row reads the running function's dense slots (its miss walks: `row_miss`) and stores through the
/// lane's own store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn value_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let (capture_slots, captures) = (
        Some(capture_reads(r.capture())),
        Some(CaptureStores::own(r)),
    );
    LaneFrame::<ACC> {
        this: r.this(),
        frame_this: Some(cx),
        capture_slots,
        captures,
        callee: (const { OP == quench_runtime::bytecode::index::LOAD_CALLEE }).then_some(cx),
        reads: captured_reads_of::<OP>(cx),
        operators: operators_of::<OP>(cx),
        ..LaneFrame::<ACC>::hosted(r, view, cx)
    }
}

/// A `LoadCapture` past the running function's own scope reads through the lane's remembered walks
/// (`Reads::of_captures`) before its walk miss.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn captured_reads_of<const OP: u16>(cx: *mut LaneContext) -> Reads {
    if const { OP == quench_runtime::bytecode::index::LOAD_CAPTURE } {
        Reads::of_captures(cx)
    } else {
        Reads::NONE
    }
}

/// A `Unary` row's pure operators (`LaneFrame::operators`), which its words leave to the lane before the general
/// step: a template part's ToString of a Number among them.
#[inline]
fn operators_of<const OP: u16>(cx: *mut LaneContext) -> Option<*mut LaneContext> {
    (const { OP == quench_runtime::bytecode::index::UNARY }).then_some(cx)
}

/// A generic row's word-decided answers, and the pure binary of its call-outs (`binary_values`); its operands
/// may name a constant, a plain local or a capture, and a comparison pair its words leave is the VM's steady
/// decision (`staged::step` over the comparison). Its `ToPropertyKey` answers through the names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn generic_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::<ACC> {
        operators: Some(cx),
        decisions: Some(Decisions(cx)),
        reads: Reads::of_jump(cx, None),
        names: Some(cx),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// A direct access addresses the memory its view resolved, as the hand handler did, and a generic access names
/// its memory by register, which `wasm_memory_of` resolves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn wasm_memory_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    // SAFETY: the view resolved this memory in the current lane run (`MemoryView::extent`).
    let memory = unsafe { view.memory.extent() };
    LaneFrame::<ACC> {
        memory: Some(memory),
        memories: Some(WasmMemories { context: cx }),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// A SIMD row reads and defines vector cells through the lane context's heap.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn wasm_vector_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::<ACC> {
        vectors: Some(WasmVectors { context: cx }),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// A `GetField` of a local slot reads the plain local its record names (`plain_local_operand`), which the
/// row's base is; any other local leaves to the record's miss (`local_field_miss`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn local_object_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let local = quench_runtime::bytecode::FieldBase(i.b)
        .local_index()
        .and_then(|slot| crate::dispatch_fast::plain_local_operand(cx, slot));
    LaneFrame::<ACC> {
        local_object: local.map(Value::to_bits),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// The frame of the rows that read the activation's locals (`LaneFrame::local_slot`). A window record
/// (`FLAG_WINDOW`) in an activation that holds an environment reads the window's locals. An env-free
/// activation reads a Wasm activation's window locals, else its frame's, which a root body's frame does not
/// hold. Other local accesses take the bare frame.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn local_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    if const { FLAG == FLAG_KEPT_MARKER || FLAG == FLAG_KEPT_OBJECT } {
        return kept_arguments_frame::<ACC, FLAG>(cx, r, view);
    }
    if !unsafe { (*cx).registers }.env().is_deleted() {
        return if FLAG == FLAG_WINDOW {
            LaneFrame::<ACC>::with_window_locals(r, view, window_locals(r, i))
        } else {
            LaneFrame::<ACC>::new(r, view)
        };
    }
    match wasm_window_locals(cx, r) {
        Some(first) => LaneFrame::<ACC>::with_window_locals(r, view, first),
        None => frame_local_slots(cx, r, view),
    }
}

/// The first local of an environment window's run: the window record's base, past its environment and slot
/// words (`WINDOW_LOCALS`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn window_locals(r: Registers, i: &LaneInstruction) -> *mut Value {
    let base = usize::from(quench_runtime::staged::window_base(i.imm()))
        + usize::from(crate::dispatch_fast::WINDOW_LOCALS);
    r.0.wrapping_add(base)
}

/// The first local of a Wasm activation the lane runs in its window, which holds its locals after its
/// registers (`fill_callee_window`). `None` in any other program, or where no lane activation runs.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn wasm_window_locals(cx: *mut LaneContext, r: Registers) -> Option<*mut Value> {
    // SAFETY: the context's program outlives the lane run.
    if unsafe { (*(*cx).code).kind } != quench_runtime::bytecode::ProgramKind::Wasm {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let activation = vm.lane_stack.top_frame()?;
    // SAFETY: the activation's function is the program's.
    let code = unsafe { &*(*cx).code };
    let registers = code.function_get(activation.function() as usize)?.registers;
    Some(r.0.wrapping_add(usize::from(registers)))
}

/// The frame's live locals of an env-free activation, which a root body's frame does not hold.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn frame_local_slots<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> LaneFrame<ACC> {
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if frame.function == crate::dispatch_fast::ROOT_FUNCTION_ID {
        return LaneFrame::<ACC>::new(r, view);
    }
    let (slots, len) = (frame.locals.as_mut_ptr(), frame.locals.len());
    LaneFrame::<ACC>::with_locals(r, view, Value::DELETED, slots, len)
}

/// A keeping activation's `arguments` binding is answered by the Vm (`kept_arguments_binding`) whatever the
/// frame's locals hold, so the row needs no locals or window of its own: where the Vm declines it, the row
/// leaves to its miss, as the slot's read would.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn kept_arguments_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::<ACC> {
        kept_binding: Some((cx, FLAG == FLAG_KEPT_OBJECT)),
        ..LaneFrame::<ACC>::new(r, view)
    }
}
