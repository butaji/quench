//! Select the frame from the opcode and site before instantiating its constructor.
use super::*;

#[path = "row_families/value.rs"]
mod value;
use value::*;

type RowFrameFn<const ACC: u8> =
    fn(*mut LaneContext, Registers, super::super::Ip, &LaneInstruction, Carried) -> LaneFrame<ACC>;

const fn select_opcode_frame<const OP: u16, const ACC: u8, const FLAG: u8>()
-> Option<RowFrameFn<ACC>> {
    use quench_runtime::bytecode::{BODY_ENTRY, Decoder as D, TIER_PROLOGUE};
    use quench_runtime::staged;
    let op = LaneFields::<OP>::OPCODE;
    let dec = op.staged();
    if returns_raw_row(op) {
        Some(wasm_return_frame::<ACC>)
    } else if staged::truth_jump(op).is_some() {
        Some(heap_frame::<ACC>)
    } else if matches!(dec, Some(D::Element)) {
        Some(element_frame::<ACC, FLAG>)
    } else if staged::name_load(op).is_some() {
        Some(name_frame::<ACC, FLAG>)
    } else if staged::wasm_gc::gc_value_op(op) {
        Some(gc_frame::<OP, ACC>)
    } else if matches!(dec, Some(D::Names)) {
        Some(names_frame::<OP, ACC, FLAG>)
    } else if OP == TIER_PROLOGUE as u16 || OP == BODY_ENTRY as u16 {
        Some(entry_frame::<ACC>)
    } else {
        None
    }
}

const fn select_js_decoder_frame<const OP: u16, const ACC: u8, const FLAG: u8>()
-> Option<RowFrameFn<ACC>> {
    use quench_runtime::bytecode::Decoder as D;
    use quench_runtime::staged;
    let op = LaneFields::<OP>::OPCODE;
    let dec = op.staged();
    if matches!(dec, Some(D::Lane)) {
        Some(string_case_frame::<OP, ACC, FLAG>)
    } else if matches!(dec, Some(D::Property))
        && OP != crate::dispatch_fast::FIELD_LEAF_READ
        && op.field_store().is_none()
    {
        Some(hosted_frame::<ACC>)
    } else if matches!(dec, Some(D::Value)) {
        Some(value_frame::<OP, ACC>)
    } else if matches!(dec, Some(D::Generic)) {
        Some(generic_frame::<ACC>)
    } else if staged::super_const_array_family(op) {
        Some(hosted_frame::<ACC>)
    } else {
        None
    }
}

const fn select_wasm_or_local_frame<const OP: u16, const ACC: u8, const FLAG: u8>() -> RowFrameFn<ACC>
{
    use quench_runtime::bytecode::Decoder as D;
    match LaneFields::<OP>::OPCODE.staged() {
        Some(D::WasmInt) => heap_frame::<ACC>,
        Some(D::WasmMemory) => wasm_memory_frame::<ACC>,
        Some(D::WasmState) => wasm_state_frame::<ACC>,
        Some(D::WasmVector) => wasm_vector_frame::<ACC>,
        _ if FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE => local_object_frame::<ACC>,
        Some(D::Local) => local_frame::<ACC, FLAG>,
        _ => plain_frame::<ACC>,
    }
}

const fn select_row_frame<const OP: u16, const ACC: u8, const FLAG: u8>() -> RowFrameFn<ACC> {
    if let Some(frame) = select_opcode_frame::<OP, ACC, FLAG>() {
        return frame;
    }
    if let Some(frame) = select_js_decoder_frame::<OP, ACC, FLAG>() {
        return frame;
    }
    select_wasm_or_local_frame::<OP, ACC, FLAG>()
}

/// A row's frame before its accumulated register. More specific opcode facts precede
/// decoder defaults. Only the selected arm can read the running activation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn row_frame_of<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    (const { select_row_frame::<OP, ACC, FLAG>() })(cx, r, ip, i, view)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn hosted_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::hosted(r, view, cx)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn wasm_state_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::instance_state(cx, r, view)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plain_frame<const ACC: u8>(
    _cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::new(r, view)
}

/// A raw return completes the Wasm activation it returns to (`lane_complete_wasm_activation`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn wasm_return_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::<ACC> {
        wasm_return: Some(cx),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// The frame of the heap alone: the lane context's heap, the rest of the frame unset.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn heap_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let heap: *const Vm = unsafe { vm(cx) };
    LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// An element row reads and stores its array through the heap; its host path is its miss sibling
/// (`get_index_miss` / `set_index_miss`), so it takes no element steps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn element_frame<const ACC: u8, const FLAG: u8>(
    _cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
    let script = view.memory.bytes.cast::<LaneContext>();
    let heap: *const Vm = unsafe { vm(script) };
    LaneFrame::<ACC> {
        heap: Some(heap),
        element_span: (FLAG == FLAG_SET || FLAG == FLAG_ORDINARY).then_some(script),
        ordinary: (FLAG == FLAG_ORDINARY).then(|| super::ordinary_shape(i)),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// A by-name load reads the binding its record's first run resolved (`FLAG`, `name_row`); an unresolved record
/// holds none, so its row misses to the resolve (`name_load_miss`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn name_frame<const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let binding = match FLAG {
        FLAG_NAME_NATIVE => Some(NameBinding::Read(NameRead::Native)),
        FLAG_NAME_UNDEFINED => Some(NameBinding::Undefined),
        FLAG_NAME_GLOBAL | FLAG_NAME_GLOBAL_SCOPED => {
            Some(NameBinding::Read(NameRead::Field(i.field_hint())))
        }
        FLAG_NAME_LEXICAL => Some(NameBinding::Read(NameRead::Lexical(i.field_hint()))),
        FLAG_NAME_INTRINSIC => Some(NameBinding::Read(NameRead::Intrinsic)),
        _ => None,
    };
    let frame = LaneFrame::<ACC> {
        scope: scope_reads::<FLAG>(cx, ip, i),
        ..LaneFrame::<ACC>::hosted(r, view, cx)
    };
    match binding {
        Some(binding) => frame.named(binding),
        None => frame,
    }
}

/// A Wasm GC value row reads nothing of the frame but its registers and the lane context its call-out runs in
/// (`wasm_gc_in_lane`): none of the name rows' hosts. Lowering emits an indirect target only before its call,
/// as the receiver's constant and then the call, so the reference call that reads the target's row is two
/// records on; a record that is not that call finds the slot's record, register or reference differ, and
/// resolves the reference itself.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn gc_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let next = super::super::following(super::super::following(ip));
    // The step of this row's opcode (`wasm_gc_in_lane::<OP>`), so only its arm is compiled.
    let step: GcValueStep = super::super::wasm_gc::wasm_gc_in_lane::<OP>;
    LaneFrame::<ACC> {
        gc_values: Some((cx, next, step)),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// The frame of a name's read, write and call rows: the arguments count, the environment and its window
/// clones, the iterator cleanups, and the protocol step (`fast_protocol_step`).
#[inline]
fn names_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let heap: *const Vm = unsafe { vm(cx) };
    let is_arg_get = const { OP == quench_runtime::bytecode::index::ARGUMENT_GET };
    let kept = if is_arg_get { i.c } else { 0 };
    let window = Register::from_raw(quench_runtime::staged::window_base(i.imm()));
    LaneFrame::<ACC> {
        heap: Some(heap),
        arguments: Some((cx, FLAG)),
        kept,
        environment: Some(EnvironmentReads::of(cx, window)),
        global_store: global_store_of::<OP, FLAG>(cx, i),
        names: Some(cx),
        clones: clone_window_of::<OP>(cx, i),
        cleanups: Some(IteratorCleanups { context: cx }),
        scope: scope_reads::<FLAG>(cx, ip, i),
        ..LaneFrame::<ACC>::hosted(r, view, cx)
    }
}

/// A global-name store writes through the record's own hint (`global_name_store`), which a window's store does
/// not take: its scope answers the name (`ScopeReads::store`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn global_store_of<const OP: u16, const FLAG: u8>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<GlobalStore> {
    if const { OP == quench_runtime::bytecode::index::STORE_NAME && FLAG != FLAG_SCOPE } {
        Some(GlobalStore {
            cx,
            hint: i.field_hint(),
        })
    } else {
        None
    }
}

/// A clone names the window its record carries above its plan (`specialize_environment_window`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn clone_window_of<const OP: u16>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<EnvironmentClones> {
    if const { OP == quench_runtime::bytecode::index::CLONE_ENV } {
        Some(EnvironmentClones {
            context: cx,
            window: Register::from_raw((i.imm() >> super::super::ENVIRONMENT_WINDOW_SHIFT) as u16),
        })
    } else {
        None
    }
}

/// A prologue record enters the activation's function in the lane context `cx` (`tier_prologue_resumed`,
/// `body_calls::enter_published_body`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn entry_frame<const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    _i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    LaneFrame::<ACC> {
        entry: Some(EntryHost { cx, ip }),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// A string-case index reads its operand from the register file (`LaneFrame::read` stands for field B), and
/// answers from the case table of the record's filter (`FLAG_CASE_FILTER`), else the VM's selector.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_case_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    _ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    let string_case = const { OP == quench_runtime::bytecode::index::STRING_CASE_INDEX };
    let string_cases = string_cases_of::<FLAG>(cx, i, string_case);
    let heap: Option<*const Vm> = if string_case {
        let heap: *const Vm = unsafe { vm(cx) };
        Some(heap)
    } else {
        None
    };
    LaneFrame::<ACC> {
        heap,
        string_cases,
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// The case table of a string-case row: its filter is the record's (`FLAG_CASE_FILTER`), else none.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn string_cases_of<const FLAG: u8>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
    string_case: bool,
) -> Option<StringCases> {
    if !string_case {
        return None;
    }
    let filter = if FLAG == FLAG_CASE_FILTER {
        unsafe { i.operand.string_case_filter }
    } else {
        std::ptr::null()
    };
    Some(StringCases {
        context: cx,
        filter,
    })
}
