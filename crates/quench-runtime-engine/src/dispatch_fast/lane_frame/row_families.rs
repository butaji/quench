//! The frame of each row family (`row_frame_of`), by the decoder the row's opcode is staged with. Each family
//! answers its frame when its predicate holds and declines (`None`) otherwise, in the order `row_frame_of` tries them.

use super::*;

#[path = "row_families/value.rs"]
mod value;
use value::*;

/// `row_frame` before its accumulated register.
#[inline(always)]
pub(super) fn row_frame_of<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    wasm_return_frame::<OP, ACC>(cx, r, ip, view)
        .or_else(|| heap_truth_frame::<OP, ACC>(cx, r, view))
        .or_else(|| element_frame::<OP, ACC>(r, ip, view))
        .or_else(|| name_frame::<OP, ACC, FLAG>(cx, r, ip, view))
        .or_else(|| gc_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| names_frame::<OP, ACC, FLAG>(cx, r, ip, view))
        .or_else(|| entry_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| string_case_frame::<OP, ACC, FLAG>(cx, r, ip, view))
        .or_else(|| hosted_frame::<OP, ACC>(cx, r, view))
        .or_else(|| value_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| generic_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| literal_frame::<OP, ACC, FLAG>(cx, r, ip, view))
        .or_else(|| wasm_int_frame::<OP, ACC>(cx, r, view))
        .or_else(|| wasm_memory_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| wasm_state_frame::<OP, ACC>(cx, r, view))
        .or_else(|| wasm_vector_frame::<OP, ACC>(cx, r, ip, view))
        .or_else(|| local_object_frame::<ACC, FLAG>(cx, r, i, view))
        .unwrap_or_else(|| local_frame::<OP, ACC, FLAG>(cx, r, ip, i, view))
}

/// A raw return completes the Wasm activation it returns to (`lane_complete_wasm_activation`).
#[inline]
fn wasm_return_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { returns_raw_row(LaneFields::<OP>::OPCODE) }) {
        return None;
    }
    let capabilities = const {
        &CapabilityTable {
            wasm_return: |cx, _, _| {
                let complete: unsafe fn(*mut (), Value) -> Option<Resumed> = |context, value| {
                    super::super::lane_complete_wasm_activation(context.cast(), value)
                };
                Some((cx.cast(), complete))
            },
            ..CapabilityTable::NONE
        }
    };
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// The frame that reads the heap: a jump on a string's (or another cell's) truth decides it from the heap
/// (`truthiness`), and so does an integer row, which reads its operands from the register file.
#[inline]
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
#[inline]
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
#[inline]
fn heap_frame<const ACC: u8>(cx: *mut LaneContext, r: Registers, view: Carried) -> LaneFrame<ACC> {
    let heap: *const Vm = unsafe { vm(cx) };
    LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::<ACC>::new(r, view)
    }
}

/// An element row reads and stores its array through the heap; a read's host path is its miss sibling
/// (the general step), so a read of a result register takes no element steps.
#[inline]
fn element_frame<const OP: u16, const ACC: u8>(
    r: Registers,
    ip: super::super::Ip,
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
    // A call inside the row would cost its fast path a stack frame.
    let reads = const {
        matches!(
            LaneFields::<OP>::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::A),
            quench_runtime::bytecode::FieldLayout::ResultRegister
        )
    };
    let capabilities = if reads {
        &CapabilityTable::NONE
    } else {
        &ELEMENT_CAPABILITIES
    };
    Some(LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::derived(r, view, script, ip, capabilities)
    })
}

/// The capabilities of an element row that stores or reads past a result register: the VM's element steps at its site.
const ELEMENT_CAPABILITIES: CapabilityTable = CapabilityTable {
    elements: |cx, _, ip| Some(ElementSteps::of(cx, ip)),
    ..CapabilityTable::NONE
};

/// A by-name load reads the binding its record's first run resolved (`FLAG`, `name_row`); an unresolved record
/// holds none, so its row misses to the resolve (`name_load_miss`).
#[inline]
fn name_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { quench_runtime::staged::name_load(LaneFields::<OP>::OPCODE).is_some() }) {
        return None;
    }
    let capabilities = const {
        &CapabilityTable {
            host: named_host::<FLAG>,
            scope: scope_reads::<FLAG>,
            ..CapabilityTable::NONE
        }
    };
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// The lane's hosts for a by-name load, with the binding its record resolved.
#[inline(always)]
fn named_host<const FLAG: u8>(
    cx: *mut LaneContext,
    _: Registers,
    ip: super::super::Ip,
) -> Option<LaneHost> {
    // SAFETY: the frame's record, live for the row.
    let i = unsafe { &*ip };
    let name = match FLAG {
        FLAG_NAME_NATIVE => Some(NameBinding::Read(NameRead::Native)),
        FLAG_NAME_UNDEFINED => Some(NameBinding::Undefined),
        FLAG_NAME_GLOBAL | FLAG_NAME_GLOBAL_SCOPED => {
            Some(NameBinding::Read(NameRead::Field(i.field_hint())))
        }
        FLAG_NAME_LEXICAL => Some(NameBinding::Read(NameRead::Lexical(i.field_hint()))),
        FLAG_NAME_INTRINSIC => Some(NameBinding::Read(NameRead::Intrinsic)),
        _ => None,
    };
    Some(LaneHost {
        name,
        ..LaneHost::of(cx)
    })
}

/// A Wasm GC value row reads nothing of the frame but its registers and the lane context its call-out runs in
/// (`wasm_gc_in_lane`): none of the name rows' hosts. Lowering emits an indirect target only before its call,
/// as the receiver's constant and then the call, so the reference call that reads the target's row is two
/// records on; a record that is not that call finds the slot's record, register or reference differ, and
/// resolves the reference itself.
#[inline]
fn gc_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const { quench_runtime::staged::wasm_gc::gc_value_op(LaneFields::<OP>::OPCODE) }) {
        return None;
    }
    let capabilities = const {
        &CapabilityTable {
            gc_values: |cx, _, ip| {
                let next = super::super::following(super::super::following(ip));
                // The step of this row's opcode (`wasm_gc_in_lane::<OP>`), so only its arm is compiled.
                let step: GcValueStep = super::super::wasm_gc::wasm_gc_in_lane::<OP>;
                Some((cx.cast(), next, step))
            },
            ..CapabilityTable::NONE
        }
    };
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// The frame of a name's read, write and call rows: the arguments count, the environment and its window
/// clones, the iterator cleanups, and the names step (`fast_names_step`).
#[inline]
fn names_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
) -> Option<LaneFrame<ACC>> {
    if !(const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Names)
        )
    }) {
        return None;
    }
    let heap: *const Vm = unsafe { vm(cx) };
    Some(LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::derived(r, view, cx, ip, names_capabilities::<OP, FLAG>())
    })
}

/// The capabilities of a name's read, write and call rows (`names_frame`).
#[inline(always)]
const fn names_capabilities<const OP: u16, const FLAG: u8>() -> &'static CapabilityTable {
    const {
        &CapabilityTable {
            host: hosted,
            arguments: |cx, _, _| Some((cx.cast(), arguments_count_of::<FLAG>())),
            // An element read names the running function's register count, which its kept values follow.
            // SAFETY: the frame's record, live for the row.
            kept: |_, _, ip| {
                if OP == quench_runtime::staged::ARGUMENT_GET_ROW {
                    unsafe { (*ip).c }
                } else {
                    0
                }
            },
            environment: environment_reads_of,
            global_store: global_store_of::<OP, FLAG>,
            names: |cx, _, _| {
                let names: NamesStep = fast_names_step;
                Some((cx.cast(), names))
            },
            clones: clone_window_of::<OP>,
            cleanups: iterator_cleanups_of,
            scope: scope_reads::<FLAG>,
            ..CapabilityTable::NONE
        }
    }
}

/// The count of a function's arguments: one the view proved to read its function's kept arguments (`FLAG_SET`)
/// takes a keeping activation's count without finding the function.
#[inline]
fn arguments_count_of<const FLAG: u8>() -> unsafe fn(*mut (), u16) -> Option<Value> {
    if FLAG == FLAG_SET {
        |context, slot| unsafe { super::super::arguments_count::<true>(context.cast(), slot) }
    } else {
        |context, slot| unsafe { super::super::arguments_count::<false>(context.cast(), slot) }
    }
}

/// The environment of the running lane's `cx`: its reads and writes, and its slot reads and writes.
#[inline]
fn environment_reads_of(
    cx: *mut LaneContext,
    _: Registers,
    _: super::super::Ip,
) -> Option<EnvironmentReads> {
    Some(EnvironmentReads {
        context: cx.cast(),
        read: environment_read,
        write: environment_write_storage,
        slot_read: environment_slot_read,
        slot_write: environment_slot_write,
    })
}

/// The iterator cleanup stack of the running lane (`iterator_push_in_lane`, `iterator_pop_in_lane`).
#[inline]
fn iterator_cleanups_of(
    cx: *mut LaneContext,
    _: Registers,
    _: super::super::Ip,
) -> Option<IteratorCleanups> {
    Some(IteratorCleanups {
        context: cx.cast(),
        push: iterator_push_in_lane,
        pop: iterator_pop_in_lane,
    })
}

/// A global-name store writes through the record's own hint (`global_name_store`), which a window's store does
/// not take: its scope answers the name (`ScopeReads::store`).
#[inline]
fn global_store_of<const OP: u16, const FLAG: u8>(
    cx: *mut LaneContext,
    _: Registers,
    ip: super::super::Ip,
) -> Option<GlobalStore> {
    if const { OP == quench_runtime::staged::GLOBAL_WRITE_ROW && FLAG != FLAG_SCOPE } {
        Some(GlobalStore {
            cx: cx.cast(),
            // SAFETY: the frame's record, live for the row.
            hint: unsafe { &*ip }.field_hint(),
            store: global_name_store,
        })
    } else {
        None
    }
}

/// A clone names the window its record carries above its plan (`specialize_environment_window`).
#[inline]
fn clone_window_of<const OP: u16>(
    cx: *mut LaneContext,
    _: Registers,
    ip: super::super::Ip,
) -> Option<EnvironmentClones> {
    if const { OP == quench_runtime::staged::CLONE_ENV_ROW } {
        Some(EnvironmentClones {
            context: cx.cast(),
            // SAFETY: the frame's record, live for the row.
            window: (unsafe { &*ip }.imm() >> super::super::ENVIRONMENT_WINDOW_SHIFT) as u16,
            run: super::super::clone_environment_of,
        })
    } else {
        None
    }
}

/// A prologue record enters the activation's function in the lane context `cx` (`tier_prologue_resumed`,
/// `body_calls::enter_published_body`), erased of its host so the frame names no `H`.
#[inline]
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
    let capabilities = &ENTRY_CAPABILITIES;
    Some(LaneFrame::derived(r, view, cx, ip, capabilities))
}

/// The capabilities of a prologue record: the activation entries of the lane context.
const ENTRY_CAPABILITIES: CapabilityTable = CapabilityTable {
    entry: |cx, _, ip| {
        Some(EntryHost {
            cx: cx.cast(),
            ip,
            tier: |context, r, view, function, parameters| {
                tier_prologue_resumed(context.cast(), r, view, function, parameters)
            },
            body: |context, ip, r, view, function, binds_this| {
                body_calls::enter_published_body(context.cast(), ip, r, view, function, binds_this)
            },
        })
    },
    ..CapabilityTable::NONE
};

/// A string-case index reads its operand from the register file (`LaneFrame::read` stands for field B), and
/// answers from the case table of the record's filter (`FLAG_CASE_FILTER`), else the VM's selector.
#[inline]
fn string_case_frame<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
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
    if !(const { OP == quench_runtime::staged::STRING_CASE_INDEX_ROW }) {
        return Some(LaneFrame::new(r, view));
    }
    let heap: *const Vm = unsafe { vm(cx) };
    Some(LaneFrame::<ACC> {
        heap: Some(heap),
        ..LaneFrame::derived(
            r,
            view,
            cx,
            ip,
            const {
                &CapabilityTable {
                    string_cases: string_cases_of::<FLAG>,
                    ..CapabilityTable::NONE
                }
            },
        )
    })
}

/// The case table of a string-case row: its filter is the record's (`FLAG_CASE_FILTER`), else none.
#[inline(always)]
fn string_cases_of<const FLAG: u8>(
    cx: *mut LaneContext,
    _: Registers,
    ip: super::super::Ip,
) -> Option<StringCases> {
    // SAFETY: the frame's record, live for the row.
    let i = unsafe { &*ip };
    let filter = if FLAG == FLAG_CASE_FILTER {
        unsafe { i.operand.string_case_filter }
    } else {
        std::ptr::null()
    };
    Some(StringCases {
        context: cx.cast(),
        filter,
        index: super::super::string_case_filter::case_index_in_lane,
    })
}
