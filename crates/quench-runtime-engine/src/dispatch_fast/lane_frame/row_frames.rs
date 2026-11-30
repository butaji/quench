use super::*;

/// `row_frame` before its accumulated register.
#[inline(always)]
pub(super) fn row_frame_of<const OP: u16, const ACC: u8, const FLAG: u8>(cx: *mut LaneContext, r: Registers, ip: super::super::Ip, i: &LaneInstruction, view: Carried) -> LaneFrame<ACC> {
    if const { returns_raw_row(LaneFields::<OP>::OPCODE) } {
        // A raw return completes the Wasm activation it returns to (`lane_complete_wasm_activation`).
        let complete: unsafe fn(*mut (), Value) -> Option<Resumed> = |context, value| super::super::lane_complete_wasm_activation(context.cast(), value);
        return LaneFrame::<ACC> { wasm_return: Some((cx.cast(), complete)), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { quench_runtime::staged::truth_jump(LaneFields::<OP>::OPCODE).is_some() } {
        // A jump on a string's (or another cell's) truth decides it from the heap (`truthiness`).
        let heap: *const Vm = unsafe { vm(cx) };
        return LaneFrame::<ACC> { heap: Some(heap), ..LaneFrame::<ACC>::new(r, view) };
    }
    let locals = const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Local)) };
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Element)) } {
        // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
        let script = view.memory.bytes.cast::<LaneContext>();
        let heap: *const Vm = unsafe { vm(script) };
        // A read's host path is its miss sibling (`row_index_read_miss`): a call inside the row
        // would cost its fast path a stack frame.
        let reads = const { matches!(LaneFields::<OP>::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::A), quench_runtime::bytecode::FieldLayout::ResultRegister) };
        let elements = if reads { None } else { Some(ElementSteps::of(script, ip)) };
        return LaneFrame::<ACC> { heap: Some(heap), elements, ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { quench_runtime::staged::name_load(LaneFields::<OP>::OPCODE).is_some() } {
        // A by-name load reads the binding its record's first run resolved (`FLAG`, `name_row`);
        // an unresolved record holds none, so its row misses to the resolve (`name_load_miss`).
        let binding = match FLAG {
            FLAG_NAME_NATIVE => Some(NameBinding::Read(NameRead::Native)),
            FLAG_NAME_UNDEFINED => Some(NameBinding::Undefined),
            FLAG_NAME_GLOBAL | FLAG_NAME_GLOBAL_SCOPED => Some(NameBinding::Read(NameRead::Field(i.field_hint()))),
            FLAG_NAME_LEXICAL => Some(NameBinding::Read(NameRead::Lexical(i.field_hint()))),
            FLAG_NAME_INTRINSIC => Some(NameBinding::Read(NameRead::Intrinsic)),
            _ => None,
        };
        let frame = LaneFrame::<ACC> { scope: scope_reads::<FLAG>(cx, ip, i), ..LaneFrame::<ACC>::hosted(r, view, cx) };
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
        return LaneFrame::<ACC> { gc_values: Some((cx.cast(), next, step)), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
        let heap: *const Vm = unsafe { vm(cx) };
        // A count the view proved to read its function's kept arguments (`FLAG_SET`) takes a
        // keeping activation's count without finding the function.
        let count: unsafe fn(*mut (), u16) -> Option<Value> = if FLAG == FLAG_SET {
            |context, slot| unsafe { super::super::arguments_count::<true>(context.cast(), slot) }
        } else {
            |context, slot| unsafe { super::super::arguments_count::<false>(context.cast(), slot) }
        };
        let environment = EnvironmentReads { context: cx.cast(), read: environment_read, write: environment_write_storage,
            slot_read: environment_slot_read, slot_write: environment_slot_write };
        // A global-name store writes through the record's own hint (`global_name_store`), which a window's
        // store does not take: its scope answers the name (`ScopeReads::store`).
        let global_store = if const { OP == quench_runtime::staged::GLOBAL_WRITE_ROW } && FLAG != FLAG_SCOPE {
            Some(GlobalStore { cx: cx.cast(), hint: i.field_hint(), store: global_name_store })
        } else {
            None
        };
        let names: NamesStep = fast_names_step;
        // A clone names the window its record carries above its plan (`specialize_environment_window`).
        let clones = if const { OP == quench_runtime::staged::CLONE_ENV_ROW } {
            Some(EnvironmentClones { context: cx.cast(), window: (i.imm() >> super::super::ENVIRONMENT_WINDOW_SHIFT) as u16,
                run: super::super::clone_environment_of })
        } else {
            None
        };
        // The iterator cleanup stack of the running lane (`iterator_push_in_lane`, `iterator_pop_in_lane`).
        let cleanups = IteratorCleanups { context: cx.cast(), push: iterator_push_in_lane, pop: iterator_pop_in_lane };
        // An element read names the running function's register count, which its kept values follow.
        let kept = if const { OP == quench_runtime::staged::ARGUMENT_GET_ROW } { i.c } else { 0 };
        return LaneFrame::<ACC> { heap: Some(heap), arguments: Some((cx.cast(), count)), kept, environment: Some(environment), global_store, names: Some((cx.cast(), names)),
            clones, cleanups: Some(cleanups), scope: scope_reads::<FLAG>(cx, ip, i), ..LaneFrame::<ACC>::hosted(r, view, cx) };
    }
    if const { OP == quench_runtime::bytecode::TIER_PROLOGUE as u16 || OP == quench_runtime::bytecode::BODY_ENTRY as u16 } {
        // A prologue record enters the activation's function in the lane context `cx` (`tier_prologue_resumed`,
        // `body_calls::enter_published_body`), erased of its host so the frame names no `H`.
        let entry = EntryHost {
            cx: cx.cast(),
            ip,
            tier: |context, r, view, function, parameters| tier_prologue_resumed(context.cast(), r, view, function, parameters),
            body: |context, ip, r, view, function, binds_this| body_calls::enter_published_body(context.cast(), ip, r, view, function, binds_this),
        };
        return LaneFrame::<ACC> { entry: Some(entry), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Lane)) } {
        // A string-case index reads its operand from the register file (`LaneFrame::read` stands for field B),
        // and answers from the case table of the record's filter (`FLAG_CASE_FILTER`), else the VM's selector.
        let string_case = const { OP == quench_runtime::staged::STRING_CASE_INDEX_ROW };
        let string_cases = if string_case {
            let filter = if FLAG == FLAG_CASE_FILTER { unsafe { i.operand.string_case_filter } } else { std::ptr::null() };
            Some(StringCases { context: cx.cast(), filter, index: super::super::string_case_filter::case_index_in_lane })
        } else {
            None
        };
        let heap: Option<*const Vm> = if string_case {
            let heap: *const Vm = unsafe { vm(cx) };
            Some(heap)
        } else {
            None
        };
        return LaneFrame::<ACC> { heap, string_cases, ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Element)) } {
        // A JavaScript view carries its context (`script_handler!`), so no thread-local load.
        let context = view.memory.bytes;
        let heap: *const Vm = unsafe { vm(context.cast::<LaneContext>()) };
        // A row a proof names (`FLAG_SET`) reads and stores its array through the proof's span.
        let element_span = if const { FLAG == FLAG_SET } { Some((context, proof_span as ElementSpan)) } else { None };
        return LaneFrame::<ACC> { heap: Some(heap), element_span, ..LaneFrame::<ACC>::new(r, view) };
    }
    // A deletion's staged row makes the host's deleter (`LaneFrame::delete_property`), which a hosted frame carries.
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Property))
        && OP != super::super::FIELD_LEAF_READ && LaneFields::<OP>::OPCODE.field_store().is_none() } {
        return LaneFrame::<ACC>::hosted(r, view, cx);
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Value)) } {
        // A value row may read `this`: the context word, else the frame's (`this_in_lane`), read lazily.
        let read: unsafe fn(*mut ()) -> Option<Value> = |context| {
            let cx = context.cast::<LaneContext>();
            unsafe { super::super::this_in_lane(cx, (*cx).registers) }
        };
        // A capture row reads the running function's dense slots (its miss walks: `row_miss`) and
        // stores through the lane's own store.
        let (capture_slots, captures) = (Some(capture_reads(r.capture())), Some(CaptureStores::own(r)));
        // A `LoadCapture` past the running function's own scope reads through the lane's remembered
        // walks (`Reads::of_captures`) before its walk miss.
        let reads = if const { OP == quench_runtime::staged::LOAD_CAPTURE_ROW } { Reads::of_captures(cx) } else { Reads::NONE };
        // A `LoadCallee` row reads the running function (`running_callee`).
        let callee: Option<(*mut (), unsafe fn(*mut ()) -> Option<Value>)> = if const { OP == quench_runtime::staged::LOAD_CALLEE_ROW } {
            let read: unsafe fn(*mut ()) -> Option<Value> = super::super::running_callee;
            Some((cx.cast(), read))
        } else {
            None
        };
        // A `Unary` row its words leave (a template part's ToString of a Number) asks the lane's pure
        // unary (`unary_values`) before the general step; no other value row holds it.
        let (binary, unary): (Option<(*mut (), unsafe fn(*mut (), u32, Value, Value) -> Option<Value>)>, Option<unsafe fn(*mut (), u32, Value) -> Option<Value>>) =
            if const { OP == quench_runtime::staged::UNARY_ROW } {
                (Some((cx.cast(), |context, operator, left, right| unsafe { super::super::binary_values(context.cast(), operator, left, right) })),
                 Some(|context, operator, operand| unsafe { super::super::unary_values(context.cast(), operator, operand) }))
            } else { (None, None) };
        // A `typeof` row answers a heap value's kind and a name's string in the lane context (`LaneHost`).
        return LaneFrame::<ACC> { this: r.this(), frame_this: Some((cx.cast(), read)), capture_slots, captures, callee, reads, binary, unary,
            ..LaneFrame::<ACC>::hosted(r, view, cx) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Generic)) } {
        // A generic row's word-decided answers, and the pure binary of its call-outs (`binary_values`).
        let binary: unsafe fn(*mut (), u32, Value, Value) -> Option<Value> = generic_binary_values;
        // Its operands may name a constant, a plain local or a capture, and a comparison pair its words
        // leave is the VM's steady decision (`staged::step` over the comparison).
        // Its `ToPropertyKey` answers a primitive's key through the names step (`fast_names_step`).
        let names: NamesStep = fast_names_step;
        let unary: unsafe fn(*mut (), u32, Value) -> Option<Value> =
            |context, operator, operand| unsafe { super::super::unary_values(context.cast(), operator, operand) };
        return LaneFrame::<ACC> { binary: Some((cx.cast(), binary)), unary: Some(unary), decisions: Some(Decisions::of(cx)), reads: Reads::of_jump(cx, None),
            names: Some((cx.cast(), names)), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Literal)) } {
        // An allocation or an element definition makes its value in the lane context, as a staged
        // allocation does (`LaneHost::allocate`, `LaneHost::define`).
        // A window's closure is made over the window's scope (`allocate_value`).
        return LaneFrame::<ACC> { scope: scope_reads::<FLAG>(cx, ip, i), ..LaneFrame::<ACC>::hosted(r, view, cx) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmInt)) } {
        // An integer row reads its operands from the register file: the carried accumulator stands for
        // one field only, and a row reads two registers (`LaneFrame::read`).
        let heap: *const Vm = unsafe { vm(cx) };
        return LaneFrame::<ACC> { heap: Some(heap), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmMemory)) } {
        // A direct access addresses the memory its view resolved, as the hand handler did.
        // SAFETY: the view resolved this memory in the current lane run (`MemoryView::extent`).
        let memory = unsafe { view.memory.extent() };
        // A generic access names its memory by register, which `wasm_memory_of` resolves.
        let memories = WasmMemories { context: cx.cast(), resolve: wasm_memory_of, page_bits: wasm_memory_page_bits_of };
        return LaneFrame::<ACC> { memory: Some(memory), memories: Some(memories), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmState)) } {
        // An instance-state row reads and writes the VM's globals through the lane context.
        let globals = WasmGlobals { context: cx.cast(), load: super::super::wasm_instance::wasm_global_load,
            store: super::super::wasm_instance::wasm_global_store, instance_slot: super::super::wasm_instance::wasm_instance_slot };
        return LaneFrame::<ACC> { globals: Some(globals), ..LaneFrame::<ACC>::new(r, view) };
    }
    if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmVector)) } {
        // A SIMD row reads and defines vector cells through the lane context's heap.
        let vectors = WasmVectors { context: cx.cast(), read: super::super::wasm_instance::wasm_vector_read,
            alloc: super::super::wasm_instance::wasm_vector_alloc };
        return LaneFrame::<ACC> { vectors: Some(vectors), ..LaneFrame::<ACC>::new(r, view) };
    }
    // A `GetField` of a local slot reads the plain local its record names (`plain_local_operand`), which
    // the row's base is; any other local leaves to the record's miss (`local_field_miss`).
    if const { FLAG == super::super::LOCAL_FIELD_SITE } {
        let local = quench_runtime::bytecode::FieldBase(i.b).local_index().and_then(|slot| super::super::plain_local_operand(cx, slot));
        return LaneFrame::<ACC> { local_object: local.map(Value::to_bits), ..LaneFrame::<ACC>::new(r, view) };
    }
    if !locals {
        return LaneFrame::<ACC>::new(r, view);
    }
    // A keeping activation's `arguments` binding is answered by the Vm (`kept_arguments_binding`) whatever the
    // frame's locals hold, so the row needs no locals or window of its own: where the Vm declines it, the row
    // leaves to its miss, as the slot's read would.
    if const { FLAG == FLAG_KEPT_MARKER || FLAG == FLAG_KEPT_OBJECT } {
        let binding: unsafe fn(*mut (), Registers, u16) -> Option<Value> = if const { FLAG == FLAG_KEPT_OBJECT } {
            super::super::kept_arguments_binding::<true>
        } else {
            super::super::kept_arguments_binding::<false>
        };
        return LaneFrame::<ACC> { kept_binding: Some((cx.cast(), binding)), ..LaneFrame::<ACC>::new(r, view) };
    }
    // A local access holds the frame's locals only in an activation without its own environment, and
    // not a root body's frame. A window record (`FLAG_WINDOW`) in an activation that holds one reads the
    // window's locals instead. Any other leaves to its miss (`row_miss`).
    let environment_free = unsafe { (*cx).registers }.env().is_deleted();
    if FLAG == FLAG_WINDOW && !environment_free {
        return LaneFrame::<ACC> { window: Some(r.0.wrapping_add(usize::from(quench_runtime::staged::window_base(i.imm())))),
            ..LaneFrame::<ACC>::new(r, view) };
    }
    let vm = unsafe { vm(cx) };
    let frame = &mut vm.frames[unsafe { (*cx).frame() }];
    if !environment_free || frame.function == super::super::ROOT_FUNCTION_ID {
        return LaneFrame::<ACC>::new(r, view);
    }
    let (slots, len) = (frame.locals.as_mut_ptr(), frame.locals.len());
    LaneFrame::<ACC>::with_locals(r, view, Value::DELETED, slots, len)
}

/// The hand handler of checked local access `op` (`row_miss`), which the lane takes for a record
/// whose slot its frame's locals do not hold (an environment's, a mapped `arguments`' or a self
/// binding's), as the row would only leave there.
pub(crate) fn checked_local_hand(op: Op) -> Handler {
    row_miss::<FLAG_UNREAD>(op)
}

/// Where opcode `op`'s row leaves when its words do not decide it: the VM's general step, or for
/// a capture read the lane's walk, which requickens the record to the root binding it finds
/// (`load_capture_walk_miss`), for a store the first-run resolution of a global name
/// (`store_name_first_miss`).
pub(crate) const fn row_miss<const FLAG: u8>(op: Op) -> Handler {
    // A numeric local target's result is the general step's to complete (`Vm::run_row_completed`).
    if local_result_site(op as u16, FLAG) {
        return general_step_in_lane;
    }
    // A `Binary` the row leaves tries the lane's pure operation before the general step.
    if quench_runtime::staged::computes_binary(op) && matches!(quench_runtime::staged::miss(op), quench_runtime::staged::Miss::General) {
        return super::super::binary_miss_in_lane;
    }
    match quench_runtime::staged::miss(op) {
        quench_runtime::staged::Miss::WalkScopes => super::super::load_capture_walk_miss,
        quench_runtime::staged::Miss::StoreNameFirst => match FLAG {
            // A window's store the scope does not take leaves to the general step.
            FLAG_SCOPE => super::super::exit_lane as Handler,
            _ => super::super::store_name_first_miss as Handler,
        },
        quench_runtime::staged::Miss::NameLoad(load) => name_load_miss::<FLAG>(load),
        quench_runtime::staged::Miss::General | quench_runtime::staged::Miss::CompareChain => general_step_in_lane,
    }
}

/// The row handler of by-name load `load` for a record in binding state `FLAG` (`generated_row`'s
/// instantiation over the load's opcode, with an accumulator-free record, since a load answers
/// no accumulator).
pub(crate) const fn name_row<const FLAG: u8>(load: quench_runtime::staged::NameLoad) -> Handler {
    match load {
        quench_runtime::staged::NameLoad::Read => generated_row!(quench_runtime::staged::LOAD_NAME_ROW, ACC_NONE, FLAG) as Handler,
        quench_runtime::staged::NameLoad::Call => generated_row!(quench_runtime::staged::LOAD_NAME_CALL_ROW, ACC_NONE, FLAG) as Handler,
        quench_runtime::staged::NameLoad::Typeof => generated_row!(quench_runtime::staged::LOAD_NAME_TYPEOF_ROW, ACC_NONE, FLAG) as Handler,
    }
}

/// Where a by-name load's row leaves when its binding does not answer it: the first run (and a
/// native's, which is resolved again) resolves the name (`load_name_resolve_miss`); a global's
/// read takes its refresh (`global_name_refresh_miss`); an undefined or intrinsic read takes
/// the general path, which the lane exits to.
pub(super) const fn name_load_miss<const FLAG: u8>(load: quench_runtime::staged::NameLoad) -> Handler {
    match load {
        quench_runtime::staged::NameLoad::Read => name_miss_kind::<FLAG, { super::super::LOAD_NAME }>(),
        quench_runtime::staged::NameLoad::Call => name_miss_kind::<FLAG, { super::super::LOAD_NAME_CALL }>(),
        quench_runtime::staged::NameLoad::Typeof => name_miss_kind::<FLAG, { super::super::LOAD_NAME_TYPEOF }>(),
    }
}

/// `name_load_miss` for the by-name load of kind `KIND`.
pub(super) const fn name_miss_kind<const FLAG: u8, const KIND: u8>() -> Handler {
    match FLAG {
        FLAG_NAME_GLOBAL | FLAG_NAME_LEXICAL => super::super::global_name_refresh_miss::<KIND, false> as Handler,
        FLAG_NAME_GLOBAL_SCOPED => super::super::global_name_refresh_miss::<KIND, true> as Handler,
        FLAG_NAME_UNDEFINED | FLAG_NAME_INTRINSIC | FLAG_SCOPE => super::super::exit_lane as Handler,
        FLAG_PROBE => super::super::probe_handler::<KIND>(),
        _ => super::super::load_name_resolve_miss::<KIND> as Handler,
    }
}

/// The row handler of a window's by-name store (`GLOBAL_WRITE_ROW` at `FLAG_SCOPE`): the scope's store first.
pub(crate) const fn scoped_store_row() -> Handler {
    generated_row!(quench_runtime::staged::GLOBAL_WRITE_ROW, ACC_NONE, FLAG_SCOPE) as Handler
}

/// The row handler of a window's environment-local store (`STORE_ENV_LOCAL_ROW`) at `FLAG`.
pub(crate) const fn scoped_local_row<const FLAG: u8>() -> Handler {
    generated_row!(quench_runtime::staged::STORE_ENV_LOCAL_ROW, ACC_NONE, FLAG) as Handler
}

/// The row handler of a closure (`MAKE_CLOSURE_ROW`) in a window, at `FLAG`.
pub(crate) const fn closure_row<const FLAG: u8>() -> Handler {
    generated_row!(quench_runtime::staged::MAKE_CLOSURE_ROW, ACC_NONE, FLAG) as Handler
}

/// Opcode `OP`'s row handler for a record of which the view proved its row's fact (`FLAG_SET`),
/// where `handler` is the plain row (`FLAG_UNREAD`, no accumulator field): a capture access at
/// depth 0 then reads its slot without testing the depth.
pub(crate) fn row_near<const OP: u16>(handler: *const ()) -> Option<Handler> {
    (handler == generated_row!(OP, ACC_NONE, FLAG_UNREAD) as Handler as *const ())
        .then_some(generated_row!(OP, ACC_NONE, FLAG_SET) as Handler)
}

/// Whether both operand fields of record `i` are registers (their tags are the register tag, 0).
#[inline(always)]
pub(crate) fn register_operands(i: &LaneInstruction) -> bool {
    (i.b | i.c) >> 14 == 0
}

/// Opcode `OP`'s row at `FLAG_REGISTERS` for `handler`, its plain row (`FLAG_UNREAD`) at any accumulator field.
pub(crate) fn registers_row<const OP: u16>(handler: *const ()) -> Option<Handler> {
    let plain: [Handler; ACC_POSITIONS] = [generated_row!(OP, ACC_NONE, FLAG_UNREAD), generated_row!(OP, ACC_A, FLAG_UNREAD),
        generated_row!(OP, ACC_B, FLAG_UNREAD), generated_row!(OP, ACC_C, FLAG_UNREAD), generated_row!(OP, ACC_PAIR, FLAG_UNREAD)];
    let registers: [Handler; ACC_POSITIONS] = [generated_row!(OP, ACC_NONE, FLAG_REGISTERS), generated_row!(OP, ACC_A, FLAG_REGISTERS),
        generated_row!(OP, ACC_B, FLAG_REGISTERS), generated_row!(OP, ACC_C, FLAG_REGISTERS), generated_row!(OP, ACC_PAIR, FLAG_REGISTERS)];
    plain.iter().position(|row| *row as *const () == handler).map(|at| registers[at])
}

/// Whether `handler` is opcode `OP`'s generated row handler (`generated_row`), at any accumulator field:
/// the passes that fuse a record by its handler find the row whichever field the view carried.
pub(crate) fn is_row<const OP: u16>(handler: *const ()) -> bool {
    is_row_flagged::<OP, FLAG_UNREAD>(handler) || is_row_flagged::<OP, FLAG_CLEAR>(handler)
        || is_row_flagged::<OP, FLAG_SET>(handler)
}

/// `is_row` at one `FLAG`.
pub(super) fn is_row_flagged<const OP: u16, const FLAG: u8>(handler: *const ()) -> bool {
    let rows: [Handler; ACC_POSITIONS] = [generated_row!(OP, ACC_NONE, FLAG), generated_row!(OP, ACC_A, FLAG),
        generated_row!(OP, ACC_B, FLAG), generated_row!(OP, ACC_C, FLAG), generated_row!(OP, ACC_PAIR, FLAG)];
    rows.iter().any(|row| *row as *const () == handler)
}

/// The row of a local read of a keeping activation's `arguments` binding (`handler`, a local read row at its unread
/// flag, any accumulator) at the kept flag: `FLAG_KEPT_OBJECT` where the binding makes an object (`object`), else
/// `FLAG_KEPT_MARKER`. `None` where `handler` is no local read row. Subsumes the forwarded and kept-object loads
/// (`lane_load_forwarded_arguments`, `lane_load_kept_arguments_object`) of the lane's hand handlers.
pub(crate) fn kept_row(handler: *const (), object: bool) -> Option<Handler> {
    kept_row_of::<{ quench_runtime::staged::LOCAL_LOAD_ROW }>(handler, object)
        .or_else(|| kept_row_of::<{ quench_runtime::staged::LOAD_LOCAL_PLAIN_ROW }>(handler, object))
}

/// `kept_row` for opcode `OP`'s rows.
pub(super) fn kept_row_of<const OP: u16>(handler: *const (), object: bool) -> Option<Handler> {
    if object { kept_row_at::<OP, FLAG_KEPT_OBJECT>(handler) } else { kept_row_at::<OP, FLAG_KEPT_MARKER>(handler) }
}

/// `kept_row_of` at one kept `FLAG`: opcode `OP`'s row at `FLAG` for the accumulator field its unread row carries.
pub(super) fn kept_row_at<const OP: u16, const FLAG: u8>(handler: *const ()) -> Option<Handler> {
    let unread: [Handler; ACC_POSITIONS] = [generated_row!(OP, ACC_NONE, FLAG_UNREAD), generated_row!(OP, ACC_A, FLAG_UNREAD),
        generated_row!(OP, ACC_B, FLAG_UNREAD), generated_row!(OP, ACC_C, FLAG_UNREAD), generated_row!(OP, ACC_PAIR, FLAG_UNREAD)];
    let kept: [Handler; ACC_POSITIONS] = [generated_row!(OP, ACC_NONE, FLAG), generated_row!(OP, ACC_A, FLAG),
        generated_row!(OP, ACC_B, FLAG), generated_row!(OP, ACC_C, FLAG), generated_row!(OP, ACC_PAIR, FLAG)];
    unread.iter().position(|row| *row as *const () == handler).map(|position| kept[position])
}


/// Where opcode `op`'s jump row leaves when its words do not decide the edge: a comparison the
/// frame leaves takes the lane's comparison chain (`binary_false_chain_miss`); any other, a truth
/// test of a heap value among them, takes the VM's general step.
pub(super) const fn jump_row_miss<const BACKWARD: bool>(op: Op) -> Handler {
    match quench_runtime::staged::miss(op) {
        quench_runtime::staged::Miss::CompareChain => super::super::binary_false_chain_miss::<BACKWARD>,
        _ => general_step_in_lane,
    }
}

/// Whether opcode `op` runs its generated jump row (`row_jump`): a jump the flow decoder
/// stages (`Decoder::Flow`), a loop's exit (`LANE_LOOP_EXIT`), whose names row makes its step and
/// its edge, a jump whose row answers its edge from a comparison (`staged::compare_jump`), or a
/// Wasm branch table, whose edge is the entry its index picks (`Edge::Entry`).
pub(crate) const fn jumps_by_row(op: Op) -> bool {
    quench_runtime::staged::wasm_branch_table(op)
        || (op.control_flow_layout().jumps()
            && (matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Flow)) || op.traits().has(quench_runtime::bytecode::Traits::LANE_LOOP_EXIT)
                || quench_runtime::staged::compare_jump(op) || quench_runtime::staged::wasm_i32_jump(op)))
}

/// Opcode `OP`'s jump row in direction `backward`.
pub(crate) const fn jump_row<const OP: u16>(backward: bool) -> Handler {
    if backward {
        row_jump!(OP, true, FLAG_UNREAD, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK })
    } else {
        row_jump!(OP, false, FLAG_UNREAD, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK })
    }
}



/// The bits of a target run's back edge record's `mode` holding its test's code (`target_comparison`; written by `target_test_word`).
pub(crate) const TARGET_TEST_SHIFT: u32 = 2;
const _: () = assert!(quench_runtime::staged::MODE_DEAD_FIRST | quench_runtime::staged::MODE_BACKWARD < 1 << TARGET_TEST_SHIFT && 16 << TARGET_TEST_SHIFT <= quench_runtime::staged::raw_bit(0));


/// The comparisons a target run's test may fix at install (`target_comparison`), in code order.
pub(super) const TARGET_COMPARISONS: [u32; 6] = {
    use oxc_ast::ast::BinaryOperator as B;
    [B::LessThan as u32, B::LessEqualThan as u32, B::GreaterThan as u32, B::GreaterEqualThan as u32,
        B::StrictEquality as u32, B::StrictInequality as u32]
};

/// Whether the fixed comparison `operator` (one of `TARGET_COMPARISONS`) holds of the int32s `left` and `right`.
#[inline(always)]
pub(crate) const fn int32_comparison_holds(operator: u32, left: i32, right: i32) -> bool {
    use oxc_ast::ast::BinaryOperator as B;
    match operator {
        o if o == B::LessThan as u32 => left < right,
        o if o == B::LessEqualThan as u32 => left <= right,
        o if o == B::GreaterThan as u32 => left > right,
        o if o == B::GreaterEqualThan as u32 => left >= right,
        o if o == B::StrictEquality as u32 => left == right,
        _ => left != right,
    }
}

/// The `mode` bits a proven loop step's back edge over `test` adds (`PROVEN_STEP`): none for a
/// register-register test; a register-constant test's int32 constant from `EQUALITY_IMMEDIATE_SHIFT`,
/// which the step compares its counter with. `None` for a test of any other constant.
pub(crate) fn proven_step_word(test: &crate::dispatch_fast::LaneInstruction, constants: &[Value]) -> Option<u64> {
    let right = Operand(test.c);
    match right.kind()? {
        quench_runtime::bytecode::OperandKind::Register => Some(0),
        quench_runtime::bytecode::OperandKind::Constant => constants.get(usize::from(right.payload()))?.as_int()
            .map(|int| u64::from(int as u32) << EQUALITY_IMMEDIATE_SHIFT),
        _ => None,
    }
}

/// The operator and operand form (`true`: a register and a constant; `false`: two registers) of the
/// fixed comparison code `code` (1 to 12, `target_comparison`).
/// The bit of a target run's comparison code (`target_comparison`) that marks a proven loop step
/// (`fused_rows`' `PROVEN_STEP`, `prove_loop_steps`).
pub(crate) const PROVEN_STEP: u8 = 0x40;

pub(crate) const fn target_comparison_of(code: u8) -> (u32, bool) {
    // Code 0 (no fixed comparison) is evaluated too where its arm is not taken: it reads the first.
    let index = code.saturating_sub(1) as usize;
    (TARGET_COMPARISONS[index / OPERAND_FORMS_INDEX], index % OPERAND_FORMS_INDEX == 1)
}
