//! The frame of each row family (`row_frame_of`), by the decoder the row's opcode is staged with.

use super::*;

/// `row_frame` before its accumulated register.
#[inline(always)] // AUDIT(TOD-2539 #22) open work order (do it, then delete this comment; never delete it unfixed): Split this 478-line fn by decoder family into fns of at most 40 lines, each family derived from the staged Decoder.
pub(super) fn row_frame_of<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    i: &LaneInstruction,
    view: Carried,
) -> LaneFrame<ACC> {
    if const { returns_raw_row(LaneFields::<OP>::OPCODE) } {
        // A raw return completes the Wasm activation it returns to (`lane_complete_wasm_activation`).
        let complete: unsafe fn(*mut (), Value) -> Option<Resumed> =
            |context, value| super::super::lane_complete_wasm_activation(context.cast(), value);
        return LaneFrame::<ACC> {
            wasm_return: Some((cx.cast(), complete)),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const { quench_runtime::staged::truth_jump(LaneFields::<OP>::OPCODE).is_some() } {
        // A jump on a string's (or another cell's) truth decides it from the heap (`truthiness`).
        let heap: *const Vm = unsafe { vm(cx) };
        return LaneFrame::<ACC> {
            heap: Some(heap),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    let locals = const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Local)
        )
    };
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Element)
        )
    } {
        // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
        let script = view.memory.bytes.cast::<LaneContext>();
        let heap: *const Vm = unsafe { vm(script) };
        // A read's host path is its miss sibling (`row_index_read_miss`): a call inside the row
        // would cost its fast path a stack frame.
        let reads = const {
            matches!(
                LaneFields::<OP>::OPCODE
                    .field_layout(quench_runtime::bytecode::InstructionField::A),
                quench_runtime::bytecode::FieldLayout::ResultRegister
            )
        };
        let elements = if reads {
            None
        } else {
            Some(ElementSteps::of(script, ip))
        };
        return LaneFrame::<ACC> {
            heap: Some(heap),
            elements,
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const { quench_runtime::staged::name_load(LaneFields::<OP>::OPCODE).is_some() } {
        // A by-name load reads the binding its record's first run resolved (`FLAG`, `name_row`);
        // an unresolved record holds none, so its row misses to the resolve (`name_load_miss`).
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
        return match binding {
            Some(binding) => frame.named(binding),
            None => frame,
        };
    }
    if const { quench_runtime::staged::wasm_gc::gc_value_op(LaneFields::<OP>::OPCODE) } {
        // A Wasm GC value row reads nothing of the frame but its registers and the lane context its
        // call-out runs in (`wasm_gc_in_lane`): none of the name rows' hosts below. Lowering emits an
        // indirect target only before its call, as the receiver's constant and then the call, so the
        // reference call that reads the target's row is two records on; a record that is not that
        // call finds the slot's record, register or reference differ, and resolves the reference itself.
        let next = super::super::following(super::super::following(ip));
        // The step of this row's opcode (`wasm_gc_in_lane::<OP>`), so only its arm is compiled.
        let step: GcValueStep = super::super::wasm_gc::wasm_gc_in_lane::<OP>;
        return LaneFrame::<ACC> {
            gc_values: Some((cx.cast(), next, step)),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Names)
        )
    } {
        let heap: *const Vm = unsafe { vm(cx) };
        // A count the view proved to read its function's kept arguments (`FLAG_SET`) takes a
        // keeping activation's count without finding the function.
        let count: unsafe fn(*mut (), u16) -> Option<Value> = if FLAG == FLAG_SET {
            |context, slot| unsafe { super::super::arguments_count::<true>(context.cast(), slot) }
        } else {
            |context, slot| unsafe { super::super::arguments_count::<false>(context.cast(), slot) }
        };
        let environment = EnvironmentReads {
            context: cx.cast(),
            read: environment_read,
            write: environment_write_storage,
            slot_read: environment_slot_read,
            slot_write: environment_slot_write,
        };
        // A global-name store writes through the record's own hint (`global_name_store`), which a window's
        // store does not take: its scope answers the name (`ScopeReads::store`).
        let global_store =
            if const { OP == quench_runtime::staged::GLOBAL_WRITE_ROW } && FLAG != FLAG_SCOPE {
                Some(GlobalStore {
                    cx: cx.cast(),
                    hint: i.field_hint(),
                    store: global_name_store,
                })
            } else {
                None
            };
        let names: NamesStep = fast_names_step;
        // A clone names the window its record carries above its plan (`specialize_environment_window`).
        let clones = if const { OP == quench_runtime::staged::CLONE_ENV_ROW } {
            Some(EnvironmentClones {
                context: cx.cast(),
                window: (i.imm() >> super::super::ENVIRONMENT_WINDOW_SHIFT) as u16,
                run: super::super::clone_environment_of,
            })
        } else {
            None
        };
        // The iterator cleanup stack of the running lane (`iterator_push_in_lane`, `iterator_pop_in_lane`).
        let cleanups = IteratorCleanups {
            context: cx.cast(),
            push: iterator_push_in_lane,
            pop: iterator_pop_in_lane,
        };
        // An element read names the running function's register count, which its kept values follow.
        let kept = if const { OP == quench_runtime::staged::ARGUMENT_GET_ROW } {
            i.c
        } else {
            0
        };
        return LaneFrame::<ACC> {
            heap: Some(heap),
            arguments: Some((cx.cast(), count)),
            kept,
            environment: Some(environment),
            global_store,
            names: Some((cx.cast(), names)),
            clones,
            cleanups: Some(cleanups),
            scope: scope_reads::<FLAG>(cx, ip, i),
            ..LaneFrame::<ACC>::hosted(r, view, cx)
        };
    }
    if const {
        OP == quench_runtime::bytecode::TIER_PROLOGUE as u16
            || OP == quench_runtime::bytecode::BODY_ENTRY as u16
    } {
        // A prologue record enters the activation's function in the lane context `cx` (`tier_prologue_resumed`,
        // `body_calls::enter_published_body`), erased of its host so the frame names no `H`.
        let entry = EntryHost {
            cx: cx.cast(),
            ip,
            tier: |context, r, view, function, parameters| {
                tier_prologue_resumed(context.cast(), r, view, function, parameters)
            },
            body: |context, ip, r, view, function, binds_this| {
                body_calls::enter_published_body(context.cast(), ip, r, view, function, binds_this)
            },
        };
        return LaneFrame::<ACC> {
            entry: Some(entry),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Lane)
        )
    } {
        // A string-case index reads its operand from the register file (`LaneFrame::read` stands for field B),
        // and answers from the case table of the record's filter (`FLAG_CASE_FILTER`), else the VM's selector.
        let string_case = const { OP == quench_runtime::staged::STRING_CASE_INDEX_ROW };
        let string_cases = if string_case {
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
        } else {
            None
        };
        let heap: Option<*const Vm> = if string_case {
            let heap: *const Vm = unsafe { vm(cx) };
            Some(heap)
        } else {
            None
        };
        return LaneFrame::<ACC> {
            heap,
            string_cases,
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Element)
        )
    } {
        // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
        let context = view.memory.bytes;
        let heap: *const Vm = unsafe { vm(context.cast::<LaneContext>()) };
        // A row a proof names (`FLAG_SET`) reads and stores its array through the proof's span.
        let element_span = if const { FLAG == FLAG_SET } {
            Some((context, proof_span as ElementSpan))
        } else {
            None
        };
        return LaneFrame::<ACC> {
            heap: Some(heap),
            element_span,
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    // A deletion's staged row makes the host's deleter (`LaneFrame::delete_property`), which a hosted frame carries.
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Property)
        ) && OP != super::super::FIELD_LEAF_READ
            && LaneFields::<OP>::OPCODE.field_store().is_none()
    } {
        return LaneFrame::<ACC>::hosted(r, view, cx);
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Value)
        )
    } {
        // A value row may read `this`: the context word, else the frame's (`this_in_lane`), read lazily.
        let read: unsafe fn(*mut ()) -> Option<Value> = |context| {
            let cx = context.cast::<LaneContext>();
            unsafe { super::super::this_in_lane(cx, (*cx).registers) }
        };
        // A capture row reads the running function's dense slots (its miss walks: `row_miss`) and
        // stores through the lane's own store.
        let (capture_slots, captures) = (
            Some(capture_reads(r.capture())),
            Some(CaptureStores::own(r)),
        );
        // A `LoadCapture` past the running function's own scope reads through the lane's remembered
        // walks (`Reads::of_captures`) before its walk miss.
        let reads = if const { OP == quench_runtime::staged::LOAD_CAPTURE_ROW } {
            Reads::of_captures(cx)
        } else {
            Reads::NONE
        };
        // A `LoadCallee` row reads the running function (`running_callee`).
        let callee: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> =
            if const { OP == quench_runtime::staged::LOAD_CALLEE_ROW } {
                let read: unsafe fn(*mut ()) -> Option<Value> = super::super::running_callee;
                Some((cx.cast(), read))
            } else {
                None
            };
        // A `Unary` row its words leave (a template part's ToString of a Number) asks the lane's pure
        // unary (`unary_values`) before the general step; no other value row holds it.
        let (binary, unary): (
            Option<(
                *mut (),
                unsafe fn(*mut (), u32, Value, Value) -> Option<Value>,
            )>,
            Option<unsafe fn(*mut (), u32, Value) -> Option<Value>>,
        ) = if const { OP == quench_runtime::staged::UNARY_ROW } {
            (
                Some((cx.cast(), |context, operator, left, right| unsafe {
                    super::super::binary_values(context.cast(), operator, left, right)
                })),
                Some(|context, operator, operand| unsafe {
                    super::super::unary_values(context.cast(), operator, operand)
                }),
            )
        } else {
            (None, None)
        };
        // A `typeof` row answers a heap value's kind and a name's string in the lane context (`LaneHost`).
        return LaneFrame::<ACC> {
            this: r.this(),
            frame_this: Some((cx.cast(), read)),
            capture_slots,
            captures,
            callee,
            reads,
            binary,
            unary,
            ..LaneFrame::<ACC>::hosted(r, view, cx)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Generic)
        )
    } {
        // A generic row's word-decided answers, and the pure binary of its call-outs (`binary_values`).
        let binary: unsafe fn(*mut (), u32, Value, Value) -> Option<Value> = generic_binary_values;
        // Its operands may name a constant, a plain local or a capture, and a comparison pair its words
        // leave is the VM's steady decision (`staged::step` over the comparison).
        // Its `ToPropertyKey` answers a primitive's key through the names step (`fast_names_step`).
        let names: NamesStep = fast_names_step;
        let unary: unsafe fn(*mut (), u32, Value) -> Option<Value> =
            |context, operator, operand| unsafe {
                super::super::unary_values(context.cast(), operator, operand)
            };
        return LaneFrame::<ACC> {
            binary: Some((cx.cast(), binary)),
            unary: Some(unary),
            decisions: Some(Decisions::of(cx)),
            reads: Reads::of_jump(cx, None),
            names: Some((cx.cast(), names)),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Literal)
        )
    } {
        // An allocation or an element definition makes its value in the lane context, as a staged
        // allocation does (`LaneHost::allocate`, `LaneHost::define`).
        // A window's closure is made over the window's scope (`allocate_value`).
        return LaneFrame::<ACC> {
            scope: scope_reads::<FLAG>(cx, ip, i),
            ..LaneFrame::<ACC>::hosted(r, view, cx)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmInt)
        )
    } {
        // An integer row reads its operands from the register file: the carried accumulator stands for
        // one field only, and a row reads two registers (`LaneFrame::read`).
        let heap: *const Vm = unsafe { vm(cx) };
        return LaneFrame::<ACC> {
            heap: Some(heap),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmMemory)
        )
    } {
        // A direct access addresses the memory its view resolved, as the hand handler did.
        // SAFETY: the view resolved this memory in the current lane run (`MemoryView::extent`).
        let memory = unsafe { view.memory.extent() };
        // A generic access names its memory by register, which `wasm_memory_of` resolves.
        let memories = WasmMemories {
            context: cx.cast(),
            resolve: wasm_memory_of,
            page_bits: wasm_memory_page_bits_of,
        };
        return LaneFrame::<ACC> {
            memory: Some(memory),
            memories: Some(memories),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmState)
        )
    } {
        // An instance-state row reads and writes the VM's globals through the lane context.
        let globals = WasmGlobals {
            context: cx.cast(),
            load: super::super::wasm_instance::wasm_global_load,
            store: super::super::wasm_instance::wasm_global_store,
            instance_slot: super::super::wasm_instance::wasm_instance_slot,
        };
        return LaneFrame::<ACC> {
            globals: Some(globals),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::WasmVector)
        )
    } {
        // A SIMD row reads and defines vector cells through the lane context's heap.
        let vectors = WasmVectors {
            context: cx.cast(),
            read: super::super::wasm_instance::wasm_vector_read,
            alloc: super::super::wasm_instance::wasm_vector_alloc,
        };
        return LaneFrame::<ACC> {
            vectors: Some(vectors),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    // A `GetField` of a local slot reads the plain local its record names (`plain_local_operand`), which
    // the row's base is; any other local leaves to the record's miss (`local_field_miss`).
    if const { FLAG == super::super::LOCAL_FIELD_SITE } {
        let local = quench_runtime::bytecode::FieldBase(i.b)
            .local_index()
            .and_then(|slot| super::super::plain_local_operand(cx, slot));
        return LaneFrame::<ACC> {
            local_object: local.map(Value::to_bits),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    if !locals {
        return LaneFrame::<ACC>::new(r, view);
    }
    // A keeping activation's `arguments` binding is answered by the Vm (`kept_arguments_binding`) whatever the
    // frame's locals hold, so the row needs no locals or window of its own: where the Vm declines it, the row
    // leaves to its miss, as the slot's read would.
    if const { FLAG == FLAG_KEPT_MARKER || FLAG == FLAG_KEPT_OBJECT } {
        let binding: unsafe fn(*mut (), Registers, u16) -> Option<Value> =
            if const { FLAG == FLAG_KEPT_OBJECT } {
                super::super::kept_arguments_binding::<true>
            } else {
                super::super::kept_arguments_binding::<false>
            };
        return LaneFrame::<ACC> {
            kept_binding: Some((cx.cast(), binding)),
            ..LaneFrame::<ACC>::new(r, view)
        };
    }
    // A local access holds the frame's locals only in an activation without its own environment, and
    // not a root body's frame. A window record (`FLAG_WINDOW`) in an activation that holds one reads the
    // window's locals instead. Any other leaves to its miss (`row_miss`).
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
    if !environment_free || frame.function == super::super::ROOT_FUNCTION_ID {
        return LaneFrame::<ACC>::new(r, view);
    }
    let (slots, len) = (frame.locals.as_mut_ptr(), frame.locals.len());
    LaneFrame::<ACC>::with_locals(r, view, Value::DELETED, slots, len)
}
