use super::*;

sharded_handler! { view_handler, protocol_row_shards, protocol_row_handler, [OP];
    /// The lane handler of a protocol record (a call, a construction, a return, an iterator or
    /// generator step, a frame or tier protocol record), generated from its staged row as
    /// `generated_row` is but with no site plan: the record decodes by its opcode's decoder, the row
    /// steps on `Concrete` over the lane's frame (`CallFrame`), and the step picks the
    /// continuation. What the lane frame does not answer leaves unresolved to the record's
    /// protocol body (`protocol_miss(MISS)`), so the body is the row's miss arm, never the record's
    /// handler. An opcode with no staged decoder decodes to nothing and takes that arm directly
    /// until its row lands.
    pub(crate) fn protocol_row<OP: u16, ACC: u8, MISS: u16>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // A plain or leaf script call's row (`call_form`) decodes by the call decoder, which the
        // generic decode (`row_decode!`) leaves out, and steps over a frame whose call hooks make the
        // proved call (`call_frame`, `CallFrame::call_hand_over`).
        if const { call_form(MISS).is_some() } {
            // A call row's records are JavaScript, whose view carries its context (`script_handler!`).
            debug_assert_eq!(view.memory.bytes.cast::<LaneContext>(), context_in_lane(), "a JavaScript view carries its context");
            // The call decoder reads a returning call's flag itself (`Invocation::of`).
            let fields = LaneFields::<OP>(i);
            let decoded = match const { LaneFields::<OP>::OPCODE.staged() } {
                Some(quench_runtime::bytecode::Decoder::Call) =>
                    Operation::decode_call(quench_runtime::staged::Fields::wide(fields), quench_runtime::staged::DecodeContext::EMPTY),
                _ => None,
            };
            let Some(operation) = decoded else {
                sibling!(const { protocol_miss(MISS) }, r, ip, view)
            };
            let mut stage = Concrete::new(std::ptr::null());
            let mut frame = call_frame::<OP, ACC, MISS>(cx, r, ip, i, view);
            // The call decoder makes a call site, or for a `super(...)` construction a spread call: only a
            // construction's row keeps more than the call arm of the step (every arm was ~10 KB per instance).
            let step = if const { quench_runtime::staged::constructs(LaneFields::<OP>::OPCODE) } {
                quench_runtime::staged::step(&mut stage, &mut frame, operation)
            } else {
                quench_runtime::staged::step_of::<{ quench_runtime::staged::op_kind::CALL }, _, _>(&mut stage, &mut frame, operation)
            };
            match step {
                Step::Value(value) => {
                    r.set(i.a, Value::from_bits(value));
                    next!(cx, r, following(ip), Carried::script_in(cx, view))
                }
                Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
                // The frame activated the callee (`CallFrame::call_hand_over`): its first record, as the
                // proved handlers continue (`script_call_prove_miss`, `script_call_leaf_prove_miss`).
                Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
                Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
            }
        }
        // A record whose result carries flags is its miss's (`returning_row` completes a return).
        if const { LaneFields::<OP>::OPCODE.result_layout().allowed_flags() != 0 } && i.a > quench_runtime::bytecode::REGISTER_MASK {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        }
        let fields = LaneFields::<OP>(i);
        let Some(operation) = row_decode!(OP, FLAG_UNREAD, fields) else {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
        if let Some(leaf) = const { return_form(MISS) } {
            frame.returns = Some((cx, leaf));
        }
        match row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation) {
            Step::Value(value) => {
                if const { !quench_runtime::staged::row_writes_result(LaneFields::<OP>::OPCODE) } {
                    r.set(i.a, Value::from_bits(value));
                }
                next!(cx, r, following(ip), Carried::script_in(cx, view))
            }
            Step::Control(LaneControl::Edge(Edge::Following)) => next!(cx, r, following(ip), Carried::script_in(cx, view)),
            // A row that suspended or completed its activation ends the run.
            Step::Control(LaneControl::Edge(Edge::Leave)) => return exit(ip),
            // A transfer resumes the register file the frame switched to.
            Step::Control(LaneControl::Resumed(resumed)) => resume!(cx, resumed),
            Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
        }
    }
}

/// The leaf form of the `Return` record whose miss is `miss` (`returning_code(RETURN_KIND, leaf)`), which
/// completes its activation in the lane (`Frame::ret`); `None` for any other miss, a constant return's among them.
pub(crate) const fn return_form(miss: u16) -> Option<u8> {
    use super::super::protocol_misses::returns::{returning_code, LEAF_FORMS, RETURN_KIND};
    if protocol_family::of(miss) != protocol_family::RETURN { return None; }
    let parameters = protocol_family::parameters(miss);
    let leaf = parameters % LEAF_FORMS;
    if parameters == returning_code(RETURN_KIND, leaf) { Some(leaf) } else { None }
}

/// The static form of the call row whose miss is `miss` (`CallForm`): a plain script call of a
/// `script_call_prove_miss` instantiation (`protocol_misses::script_call`'s argument codes), or a leaf call
/// of a `script_call_leaf_prove_miss` one (`protocol_misses::leaf_call::leaf_of`); `None` for any other
/// miss, whose record the lane frame does not answer.
pub(crate) const fn call_form(miss: u16) -> Option<CallForm> {
    use super::super::protocol_misses::script_call as code;
    let parameters = protocol_family::parameters(miss);
    match protocol_family::of(miss) {
        protocol_family::SCRIPT_CALL if parameters & !(code::PLAIN | code::RETURNS) <= code::ARGC_ANY => {
            let argc = parameters & !(code::PLAIN | code::RETURNS);
            let argc = if argc == code::ARGC_ANY { ANY_ARGC } else { argc as u16 };
            Some(CallForm { leaf: NOT_LEAF, argc, plain: parameters & code::PLAIN != 0, returns: parameters & code::RETURNS != 0 })
        }
        protocol_family::LEAF_CALL => match super::super::protocol_misses::leaf_call::leaf_of(parameters) {
            Some((leaf, argc)) if leaf >= PLAIN_LEAF && leaf <= THIS_LEAF && argc <= FIXED_ARGUMENT_COPIES =>
                Some(CallForm { leaf, argc, plain: false, returns: false }),
            _ => None,
        },
        _ => None,
    }
}

/// The argument counts `call_activation` instantiates on their own arms, besides 0 and 1.
pub(super) const ARGC_TWO: u16 = 2;
pub(super) const ARGC_THREE: u16 = 3;
/// The last fixed argument count an arm instantiates: `FIXED_ARGUMENT_COPIES`, past which an activation takes `ANY_ARGC`.
pub(super) const LAST_FIXED_ARGC: u16 = 4;

/// The hand-off of the call row whose miss is `miss` (`call_form`): its leaf form's run at its
/// argument count (`leaf_call_activation`), else the plain activation at its argument count
/// (`plain_call_activation`), each an instantiation whose count and form are constants.
pub(super) const fn call_activation(miss: u16) -> CallActivation {
    let Some(form) = call_form(miss) else { return plain_call_activation::<ANY_ARGC> };
    macro_rules! leaf {
        ($form:ident) => {
            match form.argc {
                0 => leaf_call_activation::<$form, 0> as CallActivation,
                1 => leaf_call_activation::<$form, 1>,
                ARGC_TWO => leaf_call_activation::<$form, ARGC_TWO>,
                ARGC_THREE => leaf_call_activation::<$form, ARGC_THREE>,
                _ => leaf_call_activation::<$form, LAST_FIXED_ARGC>,
            }
        };
    }
    match form.leaf {
        PLAIN_LEAF => leaf!(PLAIN_LEAF),
        CAPTURE_LEAF => leaf!(CAPTURE_LEAF),
        CONTEXT_LEAF => leaf!(CONTEXT_LEAF),
        THIS_LEAF => leaf!(THIS_LEAF),
        _ => match form.argc {
            0 => plain_call_activation::<0> as CallActivation,
            1 => plain_call_activation::<1>,
            ARGC_TWO => plain_call_activation::<ARGC_TWO>,
            ARGC_THREE => plain_call_activation::<ARGC_THREE>,
            LAST_FIXED_ARGC => plain_call_activation::<LAST_FIXED_ARGC>,
            _ => plain_call_activation::<ANY_ARGC>,
        },
    }
}

/// The plain activation of `target` past the lane frame's admission of the call record `record` at
/// `ip` (`CallActivation`): the proved arm of `plain_call_activation` from its window on, its
/// window filled from the record's (`fill_window_in_lane`) and its header pushed straight below it at
/// the admitted `depth` (`enter_plain_window`). A call that does not return its completion first runs
/// an entry cell's body (`enter_cell_body_in_lane`), as the proved arm does; a declined body re-reads
/// the depth, which it may have moved. `ARGC` is the record's argument count (`call_argument_count`).
///
/// # Safety
/// `context` is the running lane's context and `record` the call record at `ip` of the caller's
/// registers `r`; `target` is the entry the frame admitted for it (one admission compare, its
/// callee, its parameters taking the arguments, a plain activation's room at `depth`), of an
/// unpublished entry cell (its proof), and `this` the receiver it binds.
#[inline(always)]
pub(super) unsafe fn plain_call_activation<const ARGC: u16>(context: *mut (), r: Registers, ip: Ip, record: *const LaneInstruction,
    target: *const ScriptCallTarget, depth: usize, this: Value) -> Resumed {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the function's contract.
    let (vm, i, target) = unsafe { (vm(cx), &*record, &*target) };
    debug_assert!(target.entry.activates() && !target.settles());
    // A leaf entry's own call form proves it published or not (`script_call_leaf_prove_miss`).
    debug_assert!(target.entry != super::super::CallEntry::Activates || !unsafe { (*target.view).entry_published() }, "publishing unproves the view's entries");
    let argc = call_argument_count::<ARGC>(i);
    // SAFETY: the record's window of `r` holds its values.
    let passed = unsafe { r.0.add(usize::from(ImmediateLayout::call_window_base(i.imm()))).cast_const() };
    let mut depth = depth;
    // A callee whose entry cell holds a body that pays its entry runs it before any activation exists;
    // a returning call's completion is its caller's, which no body runs before.
    if i.a & quench_runtime::bytecode::RETURN_REGISTER == 0 && unsafe { (*target.view).enters_cell_body() } {
        if let Some(resumed) = super::super::enter_cell_body_in_lane(cx, r, ip, target, passed, argc, this) {
            return resumed;
        }
        // A declined body may have made the plain activations records: the push writes over the depth it left.
        depth = vm.lane_stack.plain.depth.get();
        if depth == 0 { vm.lane_stack.refresh_plain_bound(vm.lane_stack.values.top().addr()); }
    }
    let callee_registers = fill_window_in_lane(vm, target, passed, argc);
    let (registers, base) = enter_plain_window(cx, vm, r, ip, target, callee_registers, depth, argc, this, true);
    Resumed::At(registers, base, Carried::script(cx))
}

/// The leaf call of `target` of form `LEAF` past the lane frame's admission of the call record
/// `record` at `ip` (`CallActivation`): `script_call_leaf_prove_miss`'s proved arm from its run on
/// (`lane_run_leaf`). A leaf pushes no plain activation, so the depth is not read.
///
/// # Safety
/// As `plain_call_activation`, `target` an entry of leaf form `LEAF` whose parameters take `ARGC`
/// values.
#[inline(always)]
pub(super) unsafe fn leaf_call_activation<const LEAF: u8, const ARGC: u16>(context: *mut (), r: Registers, ip: Ip,
    record: *const LaneInstruction, target: *const ScriptCallTarget, _depth: usize, this: Value) -> Resumed {
    // SAFETY: the function's contract.
    let (registers, base) = unsafe { super::super::leaf_calls::lane_run_leaf::<LEAF, ARGC>(context.cast(), r, ip, &*record, &*target, this) };
    Resumed::At(registers, base, Carried::script(context.cast()))
}

/// The frame a call row of `MISS` steps over (`protocol_row`): the register file and the carried view,
/// and, for a plain or leaf script call (`call_form`), the call record its call hooks read
/// (`LaneCall`), whose form and hand-off are constants of the instantiation.
#[inline(always)]
pub(super) fn call_frame<const OP: u16, const ACC: u8, const MISS: u16>(cx: *mut LaneContext, r: Registers, ip: Ip,
    i: &LaneInstruction, view: Carried) -> LaneFrame<ACC> {
    let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
    if let Some(form) = const { call_form(MISS) } {
        // SAFETY: the running lane's context; the addresses are taken, nothing is read.
        let vm = unsafe { vm(cx) };
        frame.call = Some(LaneCall {
            context: cx.cast(),
            stack: &raw const *vm.lane_stack,
            globals: &raw const vm.realm.globals,
            record: std::ptr::from_ref(i),
            ip,
            form,
            target: std::cell::Cell::new(std::ptr::null()),
            depth: 0,
            activate: const { call_activation(MISS) },
            base: Value::UNDEFINED,
        });
    }
    frame
}

/// The frame a getter's call steps over (`getters::invoke_getter`): the read's registers, and the call of
/// the entry `target` the read resolved on `base`, handed off to `activate`.
#[inline(always)]
pub(crate) fn getter_frame(cx: *mut LaneContext, r: Registers, ip: Ip, target: &ScriptCallTarget, base: Value,
    activate: CallActivation) -> LaneFrame<ACC_NONE> {
    let vm = unsafe { vm(cx) };
    let mut frame = LaneFrame::<ACC_NONE>::new(r, Carried::script(cx));
    frame.call = Some(LaneCall { context: cx.cast(), stack: &raw const *vm.lane_stack, globals: &raw const vm.realm.globals,
        record: ip, ip, form: CallForm { leaf: NOT_LEAF, argc: 0, plain: false, returns: false }, target: std::cell::Cell::new(target),
        depth: 0, activate, base });
    frame
}

sharded_handler! { script_handler, returning_row_shards, returning_row_handler, [OP];
    /// The lane handler of a returning record of opcode `OP` at leaf form `LEAF`, whose RETURN
    /// parameter is `MISS` (`protocol_misses::returning_code`). It is generated from its staged row as
    /// `protocol_row` is, but its value completes the activation (`lane_return_value!`) instead of
    /// writing a register. The record decodes with its result flags stripped (`decode_completed`), and
    /// only a record whose flags are exactly the return reaches its row. Any other record, and any step
    /// but a value, takes the record's protocol miss, which completes the returning value itself.
    pub(crate) fn returning_row<OP: u16, LEAF: u8, MISS: u16>(cx, r, ip, i, view) {
        // Only flags exactly the return reach the row; a generic `Binary` takes its miss (2x cheaper).
        if const { quench_runtime::staged::computes_binary(LaneFields::<OP>::OPCODE) }
            || i.a & !quench_runtime::bytecode::REGISTER_MASK != quench_runtime::bytecode::RETURN_REGISTER
        {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        }
        let fields = LaneFields::<OP, FLAG_COMPLETING>(i);
        // A superinstruction's pair decodes from its parts in the program's table (`super_parts_in_lane`).
        let decoded = if const { quench_runtime::staged::super_const_array_family(LaneFields::<OP>::OPCODE) } {
            Operation::decode_literal_with(quench_runtime::staged::Fields::wide(fields), unsafe { crate::dispatch_fast::super_parts_in_lane(cx, i.imm() as usize) }, ())
        } else {
            Operation::decode(quench_runtime::staged::Fields::wide(fields), quench_runtime::staged::DecodeContext::EMPTY)
        };
        let Some(operation) = decoded else {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
        match row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation) {
            Step::Value(value) => {
                lane_return_value!(cx, ip, Value::from_bits(value), LEAF)
            }
            Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
        }
    }
}

script_handler! {
    /// The lane handler of a returning `Binary` of arithmetic operator `OPERATOR` (a `BinaryOperator`'s
    /// value) on a register and a constant, at leaf form `LEAF`, whose RETURN parameter is `MISS`
    /// (`protocol_misses::operator_return_code`). The operator is static, so the row builds the staged
    /// `Binary` operation directly (`numeric::int32_binary_operation` where the record's constant is an
    /// int32 `INT32`, else `numeric::binary_operation`): the left operand is the record's register, the
    /// right one its constant, which the record's immediate (the operator field) no longer holds, so the
    /// frame's reads answer it from the record's own constant word. It runs over the frame `returning_row`
    /// runs over, and completes the activation with its value. Any other step, and a record whose flags
    /// are not exactly the return, takes the record's protocol miss (`protocol_miss`), which completes the
    /// value itself.
    pub(crate) fn returning_operator_row<OP: u16, OPERATOR: u8, LEAF: u8, INT32: bool, MISS: u16>(cx, r, ip, i, view) {
        if i.a & !quench_runtime::bytecode::REGISTER_MASK != quench_runtime::bytecode::RETURN_REGISTER {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        }
        let destination = i.a & quench_runtime::bytecode::REGISTER_MASK;
        // The register's payload and the one constant the record holds (`Reads::of_jump`'s immediate),
        // stated as such, so the step decodes neither operand's kind.
        let left = Operand::register(i.b & Operand::PAYLOAD_MASK);
        let right = Operand::constant(0).expect("constant index 0 fits an operand");
        let number = if INT32 {
            // A relation to an int32 constant compares int32s: any other left operand leaves at the miss.
            match quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, destination, left, right) {
                Some(NumberOperation::RelationValue { destination, left, right, relation, .. }) => Some(NumberOperation::RelationValue {
                    destination, left, right, relation, domain: quench_runtime::staged::Domain::Int32 }),
                other => other,
            }
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, destination, left, right)
        };
        let Some(number) = number else {
            sibling!(const { protocol_miss(MISS) }, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = LaneFrame::<ACC_NONE> { reads: Reads::of_jump(cx, Some(i.constant())),
            ..row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view) };
        match step_binary_number::<OPERATOR, _, _>(&mut stage, &mut frame, number) {
            Step::Value(value) => {
                // An int32 row's result is an integer already; a Float64 one is made as its canonical Value
                // (`Value::number`), so an integral result is the integer it is.
                let value = Value::from_bits(value);
                let value = if INT32 { value } else { value.as_number().map_or(value, Value::number) };
                if let Some(resumed) = by_leaf!(LEAF, |L| super::super::complete_plain_activation_in_lane::<L>(cx, value)) {
                    resume!(cx, resumed)
                }
                resume!(cx, super::super::return_value_general_in_lane(cx, ip, value));
            }
            Step::Control(_) | Step::Unresolved => sibling!(const { protocol_miss(MISS) }, r, ip, view),
        }
    }
}

/// `operator_row`'s operand forms: any operands (`binary_operation`); two registers; a register and a
/// constant on the right; a register and an int32 constant on the right; an int32 constant with any
/// other operand (`int32_binary_operation` for the two int32 forms).
pub(crate) const OPERANDS_ANY: u8 = 0;
pub(crate) const OPERANDS_REGISTERS: u8 = 1;
pub(crate) const OPERANDS_REGISTER_CONSTANT: u8 = 2;
pub(crate) const OPERANDS_REGISTER_INT32: u8 = 3;
pub(crate) const OPERANDS_INT32: u8 = 4;
/// Two registers the view's int32 kinds prove int32s (`int_kinds`): read with no tag test.
pub(crate) const OPERANDS_PROVEN: u8 = 5;
/// A register the view's int32 kinds prove an int32 and an int32 constant on the right.
pub(crate) const OPERANDS_PROVEN_INT32: u8 = 6;
/// Two registers the view did not prove: their int32 tags are tested once per execution, and a pair of
/// int32s runs the `OPERANDS_PROVEN` instance; any other pair requickens the record to `OPERANDS_REGISTERS` for good.
pub(crate) const OPERANDS_GUARDED: u8 = 7;

script_handler! {
    /// The lane handler of a plain `Binary` of arithmetic operator `OPERATOR` (a `BinaryOperator`'s
    /// value) whose accumulator field is `ACC`: `generated_row`'s row with the operator a parameter of the
    /// instantiation rather than a field the row decodes and dispatches on. `FORM` (`OPERANDS_*`) states
    /// the operand kinds the view proved, so the row's operand tests fold, and whether an operand is an
    /// int32 constant, where the operation is `numeric::int32_binary_operation`'s, else
    /// `numeric::binary_operation`'s, over the record's own operands. Any step but a value hands the
    /// record to its generated row for good (`requicken`), which decides every operand pair.
    pub(crate) fn operator_row<OP: u16, ACC: u8, OPERATOR: u8, FORM: u8>(cx, r, ip, i, view) {
        let generic: Handler = generated_row!(OP, ACC, FLAG_UNREAD);
        // SAFETY: `specialize_plain_operators` chose `FORM` from the record's own operand kinds.
        unsafe {
            if const { FORM == OPERANDS_REGISTERS || FORM == OPERANDS_REGISTER_CONSTANT || FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN || FORM == OPERANDS_PROVEN_INT32 || FORM == OPERANDS_GUARDED } {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { FORM == OPERANDS_REGISTERS || FORM == OPERANDS_PROVEN || FORM == OPERANDS_GUARDED } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
            }
            if const { FORM == OPERANDS_REGISTER_CONSTANT || FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(quench_runtime::bytecode::OperandKind::Constant));
            }
        }
        // The guarded form: each register's int32 tag is tested here, once per execution; an int32 pair runs the
        // proven instance over the same record, and any other pair requickens the record to its general form for
        // good. The register kinds are asserted above.
        if const { FORM == OPERANDS_GUARDED } {
            // SAFETY: both operands are registers (asserted above).
            let (left, right) = unsafe { (Operand(i.b).register_index().unwrap_unchecked(), Operand(i.c).register_index().unwrap_unchecked()) };
            if r.int(left).is_some() && r.int(right).is_some() {
                sibling!(operator_row::<OP, ACC, OPERATOR, OPERANDS_PROVEN> as Handler, r, ip, view)
            }
            let general: Handler = operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS>;
            requicken(ip, general);
            sibling!(general, r, ip, view)
        }
        let (left, right) = (Operand(i.b), Operand(i.c));
        let number = if const { FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
            quench_runtime::staged::numeric::int32_binary_operation(OPERATOR as u32, i.a, left, right)
        } else {
            quench_runtime::staged::numeric::binary_operation(OPERATOR as u32, i.a, left, right)
        };
        let Some(number) = number else {
            requicken(ip, generic);
            sibling!(generic, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        let mut frame = row_frame::<OP, ACC, FLAG_UNREAD>(cx, r, ip, i, view);
        // A Number form's refused operands (an int32 overflow, `a * k` past int32) widen to the next form
        // below, not to the VM's binary call-out: the frame's `binary` makes `step_number` answer every
        // refusal through the call-out inside the step (`general_operators`), before the widening runs.
        // The `ANY` form keeps it, as it has no widening of its own.
        if const { FORM != OPERANDS_ANY } { frame.binary = None; }
        // The int32 constant the view folded into the record's `mode` (`specialize_plain_operators`, which
        // installs this form only with it): an int32 the row knows as one, so its constant's load, bounds
        // test and tag test fold away.
        if const { FORM == OPERANDS_REGISTER_INT32 || FORM == OPERANDS_PROVEN_INT32 } {
            frame.reads = frame.reads.with_immediate(Value::integer(i.mode as u32 as i32));
        }
        // The view's int32 kinds proved each register operand an int32 (`int_kinds`), which an
        // overflowing update of a speculative one retires before it writes a double.
        if const { FORM == OPERANDS_PROVEN || FORM == OPERANDS_PROVEN_INT32 } { frame.operands_int = true; }
        match quench_runtime::staged::step_number(&mut stage, &mut frame, Operation::Number(number)) {
            Step::Value(value) => next!(cx, r, following(ip), Carried { acc: Slot::of(Value::from_bits(value)), ..view }),
            Step::Control(_) | Step::Unresolved => {
                // An int32 form whose result left int32 (`h * 31` overflowing, a fraction) widens to
                // its Number form over the same operands, not to the generic row: only a pair the
                // Number form refuses too goes generic.
                // A proven form's result left int32: its checked Number form, over the same proven operands.
                let widened: Handler = if const { FORM == OPERANDS_PROVEN } {
                    operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTERS> as Handler
                } else if const { FORM == OPERANDS_PROVEN_INT32 } {
                    operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT> as Handler
                } else if const { FORM == OPERANDS_REGISTER_INT32 } {
                    operator_row::<OP, ACC, OPERATOR, OPERANDS_REGISTER_CONSTANT> as Handler
                } else if const { FORM == OPERANDS_INT32 } {
                    operator_row::<OP, ACC, OPERATOR, OPERANDS_ANY> as Handler
                } else {
                    // The Number form's operand pair is no Number pair: the operator's own pure operation.
                    crate::dispatch_fast::binary_operator_miss::<OPERATOR> as Handler
                };
                requicken(ip, widened);
                sibling!(widened, r, ip, view)
            }
        }
    }
}

/// The `numeric::kind` of the operation `numeric::binary_operation` (and `int32_binary_operation`) builds for
/// `operator`, read off the shared operator tables, so a row whose operator is static instantiates only that arm
/// of the Number step (`numeric::step_of`) rather than every arm: `returning_operator_row` had 110 instances of
/// about 14 KB each that a line shift in a widely inlined helper re-codegened. `ANY` for an operator no Number
/// operation denotes.
pub(crate) const fn binary_number_kind(operator: u32) -> u8 {
    use quench_runtime::staged::numeric::kind;
    use quench_runtime::vm::operations::binary_operator as code;
    macro_rules! arithmetic {
        ($($operation:ident => $operator:ident, $a:ident, $b:ident, $c:tt, $d:ident, $e:ident, $f:ident;)+) => { false $(|| operator == code::$operator)+ };
    }
    macro_rules! bitwise {
        ($($operation:ident => $operator:ident, $a:ident, $b:literal;)+) => { false $(|| operator == code::$operator)+ };
    }
    macro_rules! relation {
        ($($relation:ident => [$($operator:ident $symbol:literal),+ $(,)?], $a:ident;)+) => { false $($(|| operator == code::$operator)+)+ };
    }
    if quench_runtime::number_arithmetic_rows!(arithmetic) {
        kind::ARITHMETIC
    } else if operator == code::Remainder {
        kind::REMAINDER
    } else if quench_runtime::number_bitwise_rows!(bitwise) {
        kind::BITWISE
    } else if quench_runtime::number_relation_rows!(relation) {
        kind::RELATION_VALUE
    } else {
        kind::ANY
    }
}
