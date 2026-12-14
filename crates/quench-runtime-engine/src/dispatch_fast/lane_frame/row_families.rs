//! The frame of each row family (`row_frame_of`), by the decoder the row's opcode is staged with. Each family
//! answers its frame when its predicate holds and declines (`None`) otherwise, in the order `row_frame_of` tries them.

use super::*;

#[path = "row_families/value.rs"]
mod value;
use value::*;

/// `row_frame` before its accumulated register.
///
/// The families are tried as plain `if let` steps, not an `Option::or_else` chain: a closure per family would be a
/// closure type and an `or_else` instance per row, which the families' own predicates do not need.
#[inline(always)]
pub(super) fn row_frame_of<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    if let Some(frame) = leading_family_frame::<OP, ACC, FLAG>(cx, r, ip, i, view) {
        return frame;
    }
    if let Some(frame) = trailing_family_frame::<OP, ACC, FLAG>(cx, r, i, view) {
        return frame;
    }
    local_frame::<OP, ACC, FLAG>(cx, r, i, view)
}

/// The first nine families of `row_frame_of`, in its order.
#[inline(always)]
fn leading_family_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if let Some(frame) = wasm_return_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = heap_truth_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = element_frame::<OP, ACC, FLAG>(r, view) {
        return Some(frame);
    }
    if let Some(frame) = name_frame::<OP, ACC, FLAG>(cx, r, ip, i, view) {
        return Some(frame);
    }
    if let Some(frame) = gc_frame::<OP, ACC>(cx, r, ip, view) {
        return Some(frame);
    }
    if let Some(frame) = names_frame::<OP, ACC, FLAG>(cx, r, ip, i, view) {
        return Some(frame);
    }
    if let Some(frame) = entry_frame::<OP, ACC>(cx, r, ip, view) {
        return Some(frame);
    }
    if let Some(frame) = string_case_frame::<OP, ACC, FLAG>(cx, r, i, view) {
        return Some(frame);
    }
    hosted_frame::<OP, ACC>(cx, r, view)
}

/// The families of `row_frame_of` after the leading nine, up to the object-local family.
#[inline(always)]
fn trailing_family_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if let Some(frame) = value_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = generic_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = super_pair_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = wasm_int_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = wasm_memory_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = wasm_state_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    if let Some(frame) = wasm_vector_frame::<OP, ACC>(cx, r, view) {
        return Some(frame);
    }
    local_object_frame::<ACC, FLAG>(cx, r, i, view)
}

/// A raw return completes the Wasm activation it returns to (`lane_complete_wasm_activation`).
#[inline(always)]
fn wasm_return_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { returns_raw_row(LaneFields::<OP>::OPCODE) }) {
        return None;
    }
    Some(LaneFrame::<ACC> {
        wasm_return: Some(cx),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// The frame that reads the heap: a jump on a string's (or another cell's) truth decides it from the heap
/// (`truthiness`), and so does an integer row, which reads its operands from the register file.
#[inline(always)]
fn heap_truth_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { quench_runtime::staged::truth_jump(LaneFields::<OP>::OPCODE).is_some() }) {
        return None;
    }
    Some(heap_frame(cx, r, view))
}

/// The frame of an integer row (`WasmInt`): its operands are read from the register file, the carried
/// accumulator standing for one field only, and a row reads two registers (`LaneFrame::read`).
#[inline(always)]
fn wasm_int_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmInt)
        )
    }) {
        return None;
    }
    Some(heap_frame(cx, r, view))
}

/// The frame of the heap alone: the lane context's heap, the rest of the frame unset.
#[inline(always)]
fn heap_frame<const ACC: u8>(cx: *mut LaneContext, r: Registers, view: Carried) -> LaneFrame<ACC> {
    let heap: *const Vm = unsafe { vm(cx) };
    LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// An element row reads and stores its array through the heap; its host path is its miss sibling
/// (`get_index_miss` / `set_index_miss`), so it takes no element steps.
#[inline(always)]
fn element_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    r: Registers,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Element)
        )
    }) {
        return None;
    }
    // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
    let script = view.memory.bytes.cast::<LaneContext>();
    let heap: *const Vm = unsafe { vm(script) };
    Some(LaneFrame::<ACC> {
        heap: Some(heap),
        element_span: (FLAG == FLAG_SET).then_some(script),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// A by-name load reads the binding its record's first run resolved (`FLAG`, `name_row`); an unresolved record
/// holds none, so its row misses to the resolve (`name_load_miss`).
#[inline(always)]
fn name_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { quench_runtime::staged::name_load(LaneFields::<OP>::OPCODE).is_some() }) {
        return None;
    }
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
    Some(match binding {
        Some(binding) => frame.named(binding),
        None => frame,
    })
}

/// A Wasm GC value row reads nothing of the frame but its registers and the lane context its call-out runs in
/// (`wasm_gc_in_lane`): none of the name rows' hosts. Lowering emits an indirect target only before its call,
/// as the receiver's constant and then the call, so the reference call that reads the target's row is two
/// records on; a record that is not that call finds the slot's record, register or reference differ, and
/// resolves the reference itself.
#[inline(always)]
fn gc_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { quench_runtime::staged::wasm_gc::gc_value_op(LaneFields::<OP>::OPCODE) }) {
        return None;
    }
    let next = super::super::following(super::super::following(ip));
    // The step of this row's opcode (`wasm_gc_in_lane::<OP>`), so only its arm is compiled.
    let step: GcValueStep = super::super::wasm_gc::wasm_gc_in_lane::<OP>;
    Some(LaneFrame::<ACC> {
        gc_values: Some((cx, next, step)),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// Whether `OP` is a row of the names decoder.
#[inline(always)]
fn is_names_row<const OP: u16>() -> bool {
    const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Names)
        )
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
) -> Option<LaneFrame<ACC>> {
    if !is_names_row::<OP>() {
        return None;
    }
    let heap: *const Vm = unsafe { vm(cx) };
    let is_arg_get = const { OP == quench_runtime::staged::ARGUMENT_GET_ROW };
    let kept = if is_arg_get { i.c } else { 0 };
    let window = quench_runtime::staged::window_base(i.imm());
    Some(LaneFrame::<ACC> {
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
    })
}

/// A global-name store writes through the record's own hint (`global_name_store`), which a window's store does
/// not take: its scope answers the name (`ScopeReads::store`).
#[inline(always)]
fn global_store_of<const OP: u16, const FLAG: u8>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<GlobalStore> {
    if const { OP == quench_runtime::staged::GLOBAL_WRITE_ROW && FLAG != FLAG_SCOPE } {
        Some(GlobalStore {
            cx,
            hint: i.field_hint(),
        })
    } else {
        None
    }
}

/// A clone names the window its record carries above its plan (`specialize_environment_window`).
#[inline(always)]
fn clone_window_of<const OP: u16>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<EnvironmentClones> {
    if const { OP == quench_runtime::staged::CLONE_ENV_ROW } {
        Some(EnvironmentClones {
            context: cx,
            window: (i.imm() >> super::super::ENVIRONMENT_WINDOW_SHIFT) as u16,
        })
    } else {
        None
    }
}

/// A prologue record enters the activation's function in the lane context `cx` (`tier_prologue_resumed`,
/// `body_calls::enter_published_body`).
#[inline(always)]
fn entry_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        OP == quench_runtime::bytecode::TIER_PROLOGUE as u16
            || OP == quench_runtime::bytecode::BODY_ENTRY as u16
    }) {
        return None;
    }
    Some(LaneFrame::<ACC> {
        entry: Some(EntryHost { cx, ip }),
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// A string-case index reads its operand from the register file (`LaneFrame::read` stands for field B), and
/// answers from the case table of the record's filter (`FLAG_CASE_FILTER`), else the VM's selector.
#[inline(always)]
fn string_case_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Lane)
        )
    }) {
        return None;
    }
    let string_case = const { OP == quench_runtime::staged::STRING_CASE_INDEX_ROW };
    let string_cases = string_cases_of::<FLAG>(cx, i, string_case);
    let heap: Option<*const Vm> = if string_case {
        let heap: *const Vm = unsafe { vm(cx) };
        Some(heap)
    } else {
        None
    };
    Some(LaneFrame::<ACC> {
        heap,
        string_cases,
        ..LaneFrame::<ACC>::new(r, view)
    })
}

/// The case table of a string-case row: its filter is the record's (`FLAG_CASE_FILTER`), else none.
#[inline(always)]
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
