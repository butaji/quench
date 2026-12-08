//! The frames of the value, generic, literal, Wasm and local rows (`row_frame_of`'s later families).

use super::*;

/// A deletion's staged row makes the host's deleter (`LaneFrame::delete_property`), which a hosted frame carries.
#[inline(always)]
pub(super) fn hosted_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Property)
        ) && OP != crate::dispatch_fast::FIELD_LEAF_READ
            && LaneFields::<OP>::OPCODE.field_store().is_none()
    }) {
        return None;
    }
    Some(LaneFrame::<ACC>::hosted(r, view, cx))
}

/// A value row may read `this` (the context word, else the frame's, `this_in_lane`, read lazily), and a
/// capture row reads the running function's dense slots (its miss walks: `row_miss`) and stores through the
/// lane's own store.
#[inline(always)]
pub(super) fn value_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Value)
        )
    }) {
        return None;
    }
    let (capture_slots, captures) = (
        Some(capture_reads(r.capture())),
        Some(CaptureStores::own(r)),
    );
    Some(LaneFrame::<ACC> {
        this: r.this(),
        frame_this: Some((cx.cast(), this_reader())),
        capture_slots,
        captures,
        callee: callee_of::<OP>(cx),
        reads: captured_reads_of::<OP>(cx),
        binary: binary_of::<OP>(cx),
        unary: unary_of::<OP>(),
        ..LaneFrame::<ACC>::hosted(r, view, cx)
    })
}

/// The reader of `this` a value row holds: the lane context's word, else the frame's fixed `this`. A
/// frame's `this` not yet fixed (a lexical binding not yet resolved, a derived constructor before
/// `super()`) is the general step's, which fixes it (`Vm::checked_this_binding`): the row makes no
/// call, so it keeps no stack frame.
#[inline(always)]
fn this_reader() -> unsafe fn(*mut ()) -> Option<Value> {
    |context| {
        let cx = context.cast::<LaneContext>();
        let this = unsafe { (*cx).registers }.this();
        if !this.is_deleted() {
            return Some(this);
        }
        let frame = unsafe { &vm(cx).frames[(*cx).frame()] };
        frame.fixed_this.then_some(frame.this)
    }
}

/// A `LoadCapture` past the running function's own scope reads through the lane's remembered walks
/// (`Reads::of_captures`) before its walk miss.
#[inline(always)]
fn captured_reads_of<const OP: u16>(cx: *mut LaneContext) -> Reads {
    if const { OP == quench_runtime::staged::LOAD_CAPTURE_ROW } {
        Reads::of_captures(cx)
    } else {
        Reads::NONE
    }
}

/// A `LoadCallee` row reads the running function (`running_callee`).
#[inline(always)]
fn callee_of<const OP: u16>(
    cx: *mut LaneContext,
) -> Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> {
    if const { OP == quench_runtime::staged::LOAD_CALLEE_ROW } {
        let read: unsafe fn(*mut ()) -> Option<Value> = crate::dispatch_fast::running_callee;
        Some((cx.cast(), read))
    } else {
        None
    }
}

/// A `Unary` row's pure binary (`binary_values`), which its words leave to the lane before the general step.
#[inline(always)]
fn binary_of<const OP: u16>(
    cx: *mut LaneContext,
) -> Option<(
    *mut (),
    unsafe fn(*mut (), u32, Value, Value) -> Option<Value>,
)> {
    if const { OP == quench_runtime::staged::UNARY_ROW } {
        Some((cx.cast(), |context, operator, left, right| unsafe {
            crate::dispatch_fast::binary_values(context.cast(), operator, left, right)
        }))
    } else {
        None
    }
}

/// A `Unary` row's pure unary (`unary_values`), which a template part's ToString of a Number takes.
#[inline(always)]
fn unary_of<const OP: u16>() -> Option<unsafe fn(*mut (), u32, Value) -> Option<Value>> {
    if const { OP == quench_runtime::staged::UNARY_ROW } {
        Some(|context, operator, operand| unsafe {
            crate::dispatch_fast::unary_values(context.cast(), operator, operand)
        })
    } else {
        None
    }
}

/// A generic row's word-decided answers, and the pure binary of its call-outs (`binary_values`); its operands
/// may name a constant, a plain local or a capture, and a comparison pair its words leave is the VM's steady
/// decision (`staged::step` over the comparison). Its `ToPropertyKey` answers through the names step.
#[inline(always)]
pub(super) fn generic_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Generic)
        )
    }) {
        return None;
    }
    let binary: unsafe fn(*mut (), u32, Value, Value) -> Option<Value> = generic_binary_values;
    let names: NamesStep = fast_protocol_step;
    let unary: unsafe fn(*mut (), u32, Value) -> Option<Value> = |context, operator, operand| unsafe {
        crate::dispatch_fast::unary_values(context.cast(), operator, operand)
    };
    Some(LaneFrame::<ACC> {
        binary: Some((cx.cast(), binary)),
        unary: Some(unary),
        decisions: Some(Decisions::of(cx)),
        reads: Reads::of_jump(cx, None),
        names: Some((cx.cast(), names)),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// A literal's allocation or element definition makes its value in the lane context (`LaneHost::allocate`,
/// `LaneHost::define`), and a window's closure is made over the window's scope (`allocate_value`).
#[inline(always)]
pub(super) fn literal_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Literal)
        )
    }) {
        return None;
    }
    Some(LaneFrame::<ACC> {
        scope: scope_reads::<FLAG>(cx, ip, i),
        ..LaneFrame::<ACC>::hosted(r, view, cx)
    })
}

/// A direct access addresses the memory its view resolved, as the hand handler did, and a generic access names
/// its memory by register, which `wasm_memory_of` resolves.
#[inline(always)]
pub(super) fn wasm_memory_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmMemory)
        )
    }) {
        return None;
    }
    // SAFETY: the view resolved this memory in the current lane run (`MemoryView::extent`).
    let memory = unsafe { view.memory.extent() };
    let memories = WasmMemories {
        context: cx.cast(),
        resolve: wasm_memory_of,
        page_bits: wasm_memory_page_bits_of,
    };
    Some(LaneFrame::<ACC> {
        memory: Some(memory),
        memories: Some(memories),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// An instance-state row reads and writes the VM's globals through the lane context.
#[inline(always)]
pub(super) fn wasm_state_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmState)
        )
    }) {
        return None;
    }
    Some(LaneFrame::<ACC>::instance_state(cx, r, view))
}

/// A SIMD row reads and defines vector cells through the lane context's heap.
#[inline(always)]
pub(super) fn wasm_vector_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmVector)
        )
    }) {
        return None;
    }
    let vectors = WasmVectors {
        context: cx.cast(),
        read: crate::dispatch_fast::wasm_instance::wasm_vector_read,
        alloc: crate::dispatch_fast::wasm_instance::wasm_vector_alloc,
    };
    Some(LaneFrame::<ACC> {
        vectors: Some(vectors),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// A `GetField` of a local slot reads the plain local its record names (`plain_local_operand`), which the
/// row's base is; any other local leaves to the record's miss (`local_field_miss`).
#[inline(always)]
pub(super) fn local_object_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE }) {
        return None;
    }
    let local = quench_runtime::bytecode::FieldBase(i.b)
        .local_index()
        .and_then(|slot| crate::dispatch_fast::plain_local_operand(cx, slot));
    Some(LaneFrame::<ACC> {
        local_object: local.map(Value::to_bits),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// The frame of the rows that read the activation's locals, which a local access holds only in an activation
/// without its own environment, and not a root body's frame. Any other row takes the bare frame.
#[inline(always)]
pub(super) fn local_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Local)
        )
    }) {
        return LaneFrame::<ACC>::new(r, view);
    }
    if const { FLAG == FLAG_KEPT_MARKER || FLAG == FLAG_KEPT_OBJECT } {
        return kept_arguments_frame::<ACC, FLAG>(cx, r, view);
    }
    // A window record (`FLAG_WINDOW`) in an activation that holds an environment reads the window's locals
    // instead. Any other leaves to its miss (`row_miss`).
    let environment_free = unsafe { (*cx).registers }.env().is_deleted();
    if FLAG == FLAG_WINDOW && !environment_free {
        return LaneFrame::<ACC> {
            window: Some(
                r.0.wrapping_add(usize::from(quench_runtime::staged::window_base(i.imm()))),
            ),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if !environment_free || frame.function == crate::dispatch_fast::ROOT_FUNCTION_ID {
        return LaneFrame::<ACC>::new(r, view);
    }
    let (slots, len) = (frame.locals.as_mut_ptr(), frame.locals.len());
    LaneFrame::<ACC>::with_locals(r, view, Value::DELETED, slots, len)
}

/// A keeping activation's `arguments` binding is answered by the Vm (`kept_arguments_binding`) whatever the
/// frame's locals hold, so the row needs no locals or window of its own: where the Vm declines it, the row
/// leaves to its miss, as the slot's read would.
#[inline(always)]
fn kept_arguments_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> LaneFrame<ACC> {
    let binding: unsafe fn(*mut (), Registers, u16) -> Option<Value> =
        if const { FLAG == FLAG_KEPT_OBJECT } {
            crate::dispatch_fast::kept_arguments_binding::<true>
        } else {
            crate::dispatch_fast::kept_arguments_binding::<false>
        };
    LaneFrame::<ACC> {
        kept_binding: Some((cx.cast(), binding)),
        ..LaneFrame::<ACC>::new(r, view)
    }
}
