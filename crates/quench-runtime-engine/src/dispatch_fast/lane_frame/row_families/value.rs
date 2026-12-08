//! The frames of the value, generic, literal, Wasm and local rows (`row_frame_of`'s later families).

use super::*;

/// A deletion's staged row makes the host's deleter (`LaneFrame::delete_property`), which a hosted frame carries.
#[inline]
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
#[inline]
pub(super) fn value_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
    Some(LaneFrame::<ACC> {
        this: r.this(),
        reads: captured_reads_of::<OP>(cx),
        ..LaneFrame::derived(r, view, cx, ip, value_capabilities::<OP>())
    })
}

/// The capabilities of a value row (`value_frame`) of opcode `OP`.
#[inline(always)]
const fn value_capabilities<const OP: u16>() -> &'static CapabilityTable {
    const {
        &CapabilityTable {
            host: hosted,
            frame_this: |cx, _, _| Some((cx.cast(), this_reader())),
            capture_slots: |_, r, _| Some(capture_reads(r.capture())),
            captures: |_, r, _| Some(CaptureStores::own(r)),
            callee: callee_of::<OP>,
            binary: binary_of::<OP>,
            unary: unary_of::<OP>,
            ..CapabilityTable::NONE
        }
    }
}

/// The reader of `this` a value row holds: the lane context's word, else the frame's (`this_in_lane`).
#[inline]
fn this_reader() -> unsafe fn(*mut ()) -> Option<Value> {
    |context| {
        let cx = context.cast::<LaneContext>();
        unsafe { crate::dispatch_fast::this_in_lane(cx, (*cx).registers) }
    }
}

/// A `LoadCapture` past the running function's own scope reads through the lane's remembered walks
/// (`Reads::of_captures`) before its walk miss.
#[inline]
fn captured_reads_of<const OP: u16>(cx: *mut LaneContext) -> Reads {
    if const { OP == quench_runtime::staged::LOAD_CAPTURE_ROW } {
        Reads::of_captures(cx)
    } else {
        Reads::NONE
    }
}

/// A `LoadCallee` row reads the running function (`running_callee`).
#[inline]
fn callee_of<const OP: u16>(
    cx: *mut LaneContext,
    _: Registers,
    _: crate::dispatch_fast::Ip,
) -> Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> {
    if const { OP == quench_runtime::staged::LOAD_CALLEE_ROW } {
        let read: unsafe fn(*mut ()) -> Option<Value> = crate::dispatch_fast::running_callee;
        Some((cx.cast(), read))
    } else {
        None
    }
}

/// A `Unary` row's pure binary (`binary_values`), which its words leave to the lane before the general step.
#[inline]
fn binary_of<const OP: u16>(
    cx: *mut LaneContext,
    _: Registers,
    _: crate::dispatch_fast::Ip,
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
#[inline]
fn unary_of<const OP: u16>(
    _: *mut LaneContext,
    _: Registers,
    _: crate::dispatch_fast::Ip,
) -> Option<unsafe fn(*mut (), u32, Value) -> Option<Value>> {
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
#[inline]
pub(super) fn generic_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
    Some(LaneFrame::<ACC> {
        reads: Reads::of_jump(cx, None),
        ..LaneFrame::derived(r, view, cx, ip, &GENERIC_CAPABILITIES)
    })
}

/// The capabilities of a generic row (`generic_frame`).
const GENERIC_CAPABILITIES: CapabilityTable = CapabilityTable {
    binary: |cx, _, _| {
        let binary: unsafe fn(*mut (), u32, Value, Value) -> Option<Value> = generic_binary_values;
        Some((cx.cast(), binary))
    },
    unary: |_, _, _| {
        Some(|context, operator, operand| unsafe {
            crate::dispatch_fast::unary_values(context.cast(), operator, operand)
        })
    },
    decisions: |cx, _, _| Some(Decisions::of(cx)),
    names: |cx, _, _| {
        let names: NamesStep = fast_protocol_step;
        Some((cx.cast(), names))
    },
    ..CapabilityTable::NONE
};

/// A literal's allocation or element definition makes its value in the lane context (`LaneHost::allocate`,
/// `LaneHost::define`), and a window's closure is made over the window's scope (`allocate_value`).
#[inline]
pub(super) fn literal_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
    let capabilities = const {
        &CapabilityTable {
            host: hosted,
            scope: scope_reads::<FLAG>,
            ..CapabilityTable::NONE
        }
    };
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// A direct access addresses the memory its view resolved, as the hand handler did, and a generic access names
/// its memory by register, which `wasm_memory_of` resolves.
#[inline]
pub(super) fn wasm_memory_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
    Some(LaneFrame::<ACC> {
        memory: Some(memory),
        ..LaneFrame::derived(r, view, cx, ip, &MEMORY_CAPABILITIES)
    })
}

/// The capabilities of a memory row: the lane context's resolver of a memory value.
const MEMORY_CAPABILITIES: CapabilityTable = CapabilityTable {
    memories: |cx, _, _| {
        Some(WasmMemories {
            context: cx.cast(),
            resolve: wasm_memory_of,
            page_bits: wasm_memory_page_bits_of,
        })
    },
    ..CapabilityTable::NONE
};

/// An instance-state row reads and writes the VM's globals through the lane context.
#[inline]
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
#[inline]
pub(super) fn wasm_vector_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
    let capabilities = const {
        &CapabilityTable {
            vectors: |cx, _, _| {
                Some(WasmVectors {
                    context: cx.cast(),
                    read: crate::dispatch_fast::wasm_instance::wasm_vector_read,
                    alloc: crate::dispatch_fast::wasm_instance::wasm_vector_alloc,
                })
            },
            ..CapabilityTable::NONE
        }
    };
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// A `GetField` of a local slot reads the plain local its record names (`plain_local_operand`), which the
/// row's base is; any other local leaves to the record's miss (`local_field_miss`).
#[inline]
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
#[inline]
pub(super) fn local_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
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
        return LaneFrame::derived(r, view, cx, ip, kept_arguments_capabilities::<FLAG>());
    }
    let environment_free = unsafe { (*cx).registers }.env().is_deleted();
    if !environment_free && let Some(frame) = window_frame::<ACC, FLAG>(cx, r, ip, i, view) {
        return frame;
    }
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if !environment_free || frame.function == crate::dispatch_fast::ROOT_FUNCTION_ID {
        return LaneFrame::<ACC>::new(r, view);
    }
    let (slots, len) = (frame.locals.as_mut_ptr(), frame.locals.len());
    LaneFrame::<ACC>::with_locals(r, view, Value::DELETED, slots, len)
}

/// The frame of a window record in an activation that holds an environment: a plain slot's (`FLAG_WINDOW`)
/// reads the window's locals, an environment-owned slot's (`FLAG_WINDOW_ENVIRONMENT`) its environment. Any
/// other record's is `None`, and it leaves to its miss (`row_miss`).
#[inline]
fn window_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: crate::dispatch_fast::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    match FLAG {
        FLAG_WINDOW => Some(LaneFrame::<ACC> {
            window: Some(
                r.0.wrapping_add(usize::from(quench_runtime::staged::window_base(i.imm()))),
            ),
            ..LaneFrame::<ACC>::new(r, view)
        }),
        FLAG_WINDOW_ENVIRONMENT => Some(LaneFrame::derived(
            r,
            view,
            cx,
            ip,
            environment_capabilities(),
        )),
        _ => None,
    }
}

/// The capabilities of a local record of an environment-owned slot (`FLAG_WINDOW_ENVIRONMENT`): the activation's
/// environment, which its local store writes (`frame_store_local`).
#[inline]
const fn environment_capabilities() -> &'static CapabilityTable {
    const {
        &CapabilityTable {
            environment: super::environment_reads_of,
            ..CapabilityTable::NONE
        }
    }
}

/// The capabilities of a local read of a keeping activation's `arguments` binding (`kept_binding_of`).
#[inline(always)]
const fn kept_arguments_capabilities<const FLAG: u8>() -> &'static CapabilityTable {
    const {
        &CapabilityTable {
            kept_binding: kept_binding_of::<FLAG>,
            ..CapabilityTable::NONE
        }
    }
}

/// A keeping activation's `arguments` binding is answered by the Vm (`kept_arguments_binding`) whatever the
/// frame's locals hold, so the row needs no locals or window of its own: where the Vm declines it, the row
/// leaves to its miss, as the slot's read would.
#[inline(always)]
fn kept_binding_of<const FLAG: u8>(
    cx: *mut LaneContext,
    _: Registers,
    _: crate::dispatch_fast::Ip,
) -> Option<(*mut (), unsafe fn(*mut (), Registers, u16) -> Option<Value>)> {
    let binding: unsafe fn(*mut (), Registers, u16) -> Option<Value> =
        if const { FLAG == FLAG_KEPT_OBJECT } {
            crate::dispatch_fast::kept_arguments_binding::<true>
        } else {
            crate::dispatch_fast::kept_arguments_binding::<false>
        };
    Some((cx.cast(), binding))
}
