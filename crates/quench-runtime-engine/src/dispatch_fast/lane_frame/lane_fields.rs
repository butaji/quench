use super::*;

impl<const ACC: u8> NumericFrame<Concrete> for LaneFrame<ACC> {
    const STEP_SHARD: u8 = ACC;
    /// A register's word, or the constant or local the record names.
    #[inline(always)]
    fn operand_word(&mut self, stage: &mut Concrete, operand: Operand) -> Option<u64> {
        match operand.register_index() {
            Some(register) => Some(self.read(stage, register)),
            None => self.reads.word(operand).map(Value::to_bits),
        }
    }

    #[inline(always)]
    fn int_operand(&mut self, stage: &mut Concrete, operand: Operand, _miss: ()) -> Option<Int32<u64>> {
        // A register no accumulator stands for: its tag half-word tested in memory
        // (`Registers::int`), not the whole word loaded and masked.
        if ACC == ACC_NONE && let Some(register) = operand.register_index() {
            if self.operands_int {
                return Some(Int32::by_fact(u64::from(self.registers.get(register).to_bits() as u32), IntFact::int32_home())); // The operand form fixed int32 homes.
            }
            return self.registers.int(register); // The staged guard, lowered to the register's two dwords.
        }
        let word = self.operand_word(stage, operand)?;
        Int32::checked(Value::from_bits(word))
    }

    /// The program constant a constant operand names (`Reads::word`), which the numeric stage folds.
    #[inline(always)]
    fn constant_operand(&mut self, operand: Operand) -> Option<Value> {
        if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) { self.reads.word(operand) } else { None }
    }

    #[inline(always)]
    fn number_operand(&mut self, stage: &mut Concrete, operand: Operand, _miss: ()) -> Option<Float64<u64>> {
        let word = self.operand_word(stage, operand)?;
        Float64::checked(Value::from_bits(word))
    }

    /// The constructor's live `prototype` link, where the VM proved its `instanceof` steady: the
    /// interpreter reads it from the objects each time, so it needs no dependency.
    #[inline(always)]
    fn stable_prototype(&mut self, _stage: &mut Concrete, constructor: Register) -> Option<u64> {
        let Decisions { context, prototype, .. } = self.decisions?;
        prototype(context, self.read_value(constructor)).map(u64::from)
    }

    /// ToInt32 of an operand, as the bitwise operators read it: the staged `Int32::guard_truncating`, so the
    /// lane computes no conversion of its own (an int32 is its own, a Boolean its 0 or 1, a Number truncates).
    #[inline(always)]
    fn int32_operand(&mut self, stage: &mut Concrete, operand: Operand, miss: ()) -> Option<Int32<u64>> {
        let word = self.operand_word(stage, operand)?;
        Int32::guard_truncating(stage, word, miss)
    }

    #[inline(always)]
    fn prove_number(&mut self, _stage: &mut Concrete, register: Register, _miss: ()) -> Option<()> {
        self.read_value(register).as_number().map(|_| ())
    }

    #[inline(always)]
    fn int_result(&mut self, _stage: &mut Concrete, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }

    #[inline(always)]
    fn miss(&self) {}
    #[inline(always)]
    fn int_fact(&self) -> Boxing { Boxing::Value }
    /// The lane's registers hold tagged words, so a Number is defined as its boxed word.
    #[inline(always)]
    fn tagged_number_fact(&self) -> Option<Boxing> { Some(Boxing::Value) }
    #[inline(always)]
    fn number_fact(&self) -> Boxing { Boxing::Double }
    /// A row that holds the lane's pure binary (`binary_values`, a generic row's) asks it where its
    /// words leave an operator, as a string key's `"k" + i`: an answer it declines stays unresolved.
    #[inline(always)]
    fn general_operators(&self) -> bool { self.binary.is_some() }
}


/// A lane record read as the staged decoder's fields (`staged::Fields`), its opcode the
/// handler's const generic. The lane admits a register-defining record only without result flags
/// (a returning one takes `returning_handler`), so its `a` is the result register as it is.
#[derive(Clone, Copy)]
pub(super) struct LaneFields<'a, const OP: u16, const FLAG: u8 = FLAG_UNREAD>(pub(super) &'a LaneInstruction);

impl<const OP: u16, const FLAG: u8> LaneFields<'_, OP, FLAG> {
    // A chain's absent fourth link (`staged::NO_LINK`) names no opcode; its untaken branch still
    // names this constant, so it stands for `Nop` there.
    pub(super) const OPCODE: Op = match Op::from_index(OP as usize) {
        Some(op) => op,
        None if OP == quench_runtime::staged::NO_LINK => quench_runtime::staged::NO_LINK_OP,
        None => panic!("no such opcode"),
    };
    pub(super) const FLAG_ROLE: bool = matches!(Self::OPCODE.immediate_role(), quench_runtime::bytecode::ImmediateRole::BooleanFlag);
    pub(super) const REGISTER_B: bool = Self::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::B).is_register_field();
    pub(super) const REGISTER_C: bool = Self::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::C).is_register_field();
    pub(super) const RESULT_A: bool = matches!(Self::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::A),
        quench_runtime::bytecode::FieldLayout::ResultRegister);
    pub(super) const REGISTER_A: bool = Self::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::A).is_register_field();
    /// A call whose immediate carries eval flags: in a lane record those bits are the lane's own
    /// result marks (`ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG`, `_AWAITED_FLAG`), since no
    /// eval call runs as a lane call (`call_fits_in_lane`).
    pub(super) const CALL_MARKS: bool = matches!(Self::OPCODE.immediate_layout(),
        quench_runtime::bytecode::ImmediateLayout::CallWindowWithEvalFlags
            | quench_runtime::bytecode::ImmediateLayout::SingleArgumentCallWindowWithEvalFlags);
}

impl<const OP: u16, const FLAG: u8> quench_runtime::staged::Fields for LaneFields<'_, OP, FLAG> {
    #[inline(always)]
    fn op(self) -> Op {
        // A constant of the instantiation, so the decode's match folds to the one arm.
        Self::OPCODE
    }
    #[inline(always)] fn result_register(self) -> u16 { self.0.a }
    #[inline(always)] fn register_a(self) -> u16 { self.0.a }
    #[inline(always)] fn register_b(self) -> u16 { self.0.b }
    #[inline(always)]
    fn constant(self, _: quench_runtime::staged::DecodeContext<'_>) -> Option<Constant> {
        Some(Constant::untyped(self.0.constant()))
    }
    #[inline(always)]
    fn wide(self) -> WideInstruction {
        // SAFETY: registers fit (`fields_fit_in_lane`); flagged records are stripped here or missed first.
        let a = if const { FLAG == super::super::SINK_SITE || FLAG == FLAG_COMPLETING || local_result_site(OP, FLAG) || (OP == super::super::FIELD_LEAF_READ && super::super::returning_field_site(FLAG)) } {
            self.0.a & quench_runtime::bytecode::REGISTER_MASK
        } else { self.0.a };
        unsafe {
            // Past the flags its layout allows, a result is a register (a call's row decodes its return).
            if Self::RESULT_A { std::hint::assert_unchecked(a & !Self::OPCODE.result_layout().allowed_flags() <= quench_runtime::bytecode::REGISTER_MASK) }
            else if Self::REGISTER_A { std::hint::assert_unchecked(a <= quench_runtime::bytecode::REGISTER_MASK) }
            if Self::REGISTER_B { std::hint::assert_unchecked(self.0.b <= quench_runtime::bytecode::REGISTER_MASK) }
            if Self::REGISTER_C { std::hint::assert_unchecked(self.0.c <= quench_runtime::bytecode::REGISTER_MASK) }
        }
        // A flag the compiler writes is 0 or 1; any other word reads as set, so the flag's decode
        // is the one test.
        let imm = match (Self::FLAG_ROLE, FLAG) {
            (true, FLAG_CLEAR) => 0,
            (true, FLAG_SET) => 1,
            (true, _) => self.0.imm().min(1),
            // The view proved the immediate's high half zero (`row_near`): a capture of the running
            // function's own scope, whose depth then folds.
            (false, FLAG_SET) => self.0.imm() & u32::from(u16::MAX),
            // A lane call's result marks are no eval flags: the decode reads the window alone.
            (false, _) if Self::CALL_MARKS => self.0.imm() & !(quench_runtime::bytecode::ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG
                | quench_runtime::bytecode::ImmediateLayout::LANE_CALL_RESULT_AWAITED_FLAG),
            (false, _) => self.0.imm(),
        };
        // A sinking read's flag (`SET_THIS_REGISTER`) is its row's store, not the read's, and a returning
        // record's its row's completion: each decodes by its register alone (`a` above).
        // Both operands of a two-operand arithmetic row the view proved registers (`FLAG_REGISTERS`):
        // their tags are the register tag, so the decode's operand kind tests fold.
        let (b, c) = if FLAG == FLAG_REGISTERS {
            (self.0.b & quench_runtime::bytecode::Operand::PAYLOAD_MASK, self.0.c & quench_runtime::bytecode::Operand::PAYLOAD_MASK)
        } else { (self.0.b, self.0.c) };
        WideInstruction::new(self.op(), a, b, c, imm)
    }
}

/// `generated_row`'s `FLAG`: a row whose immediate is a boolean flag (`ImmediateRole::BooleanFlag`) reads it
/// from the record until its first run, which requickens the record to the instantiation of its flag
/// (`FLAG_CLEAR`, `FLAG_SET`), so the flag is a static operand the row folds (an increment and a
/// decrement are two handlers of one row). For any other row, `FLAG_SET` states a fact the view
/// proved of the record's immediate: its high half is zero (`row_near`).
pub(crate) const FLAG_UNREAD: u8 = 0;
pub(crate) const FLAG_CLEAR: u8 = 1;
pub(crate) const FLAG_SET: u8 = 2;
/// `generated_row`'s `FLAG` for a by-name load (`NameLoad`) whose first run resolved its name to a
/// native an internal name stands for (`NameRead::Native`).
pub(crate) const FLAG_NAME_NATIVE: u8 = 3;
/// `FLAG` of a by-name load resolved to the global `undefined` (`NameBinding::Undefined`).
pub(crate) const FLAG_NAME_UNDEFINED: u8 = 4;
/// `FLAG` of a by-name load resolved to the global object's own data field its record's hint
/// names (`NameRead::Field`).
pub(crate) const FLAG_NAME_GLOBAL: u8 = 5;
/// `FLAG` of a by-name load resolved to an intrinsic name (`NameRead::Intrinsic`).
pub(crate) const FLAG_NAME_INTRINSIC: u8 = 6;
/// `FLAG` of a by-name load a probe settled onto the global object's own data field its record's
/// hint names, in a scope that may declare the name (`settle_name_record`): as `FLAG_NAME_GLOBAL`,
/// but a refresh checks the scopes' declarations first (`global_name_refresh_miss`, `SCOPED`).
pub(crate) const FLAG_NAME_GLOBAL_SCOPED: u8 = 7;
/// `FLAG` of a by-name load of a declared global lexical name: its record's hint locates the binding by
/// index (`NameRead::Lexical`), which a refresh of a global name requickens to (`global_name_refresh_miss`).
/// Subsumes the hand `lane_load_name_lexical`, whose fast read is this row's `global_read`.
pub(crate) const FLAG_NAME_LEXICAL: u8 = 16;
/// `FLAG` of a `StringCaseIndex` record its tier filtered (`string_case_filter::specialize`): the row
/// answers from the filter the record's operand names. Not a flag role, so its immediate is whole.
pub(crate) const FLAG_CASE_FILTER: u8 = 8;
/// `FLAG` of a local-access record of a plain slot (`plain_frame_local`) in an environment window's
/// function (`specialize_environment_window`): its immediate names the window's register base above
/// its slot (`staged::window_base`). In a window activation's run the row reads the window's locals;
/// in a frame's run, the frame's own locals, as an unflagged plain record does.
pub(crate) const FLAG_WINDOW: u8 = 9;
/// `FLAG` of a by-name load or store, or a closure, in a window activation whose names resolve through its
/// scope (`ScopeReads`): the row reads or writes the scope's binding first, and any miss takes the general step.
pub(crate) const FLAG_SCOPE: u8 = 10;
/// `FLAG` of an environment-local store in such a window whose environment holds the local.
pub(crate) const FLAG_SCOPE_ENVIRONMENT: u8 = 11;
/// `FLAG` of a closure in a window activation whose names do not resolve through its scope.
pub(crate) const FLAG_WINDOW_CLOSURE: u8 = 12;
/// `FLAG` of a by-name load whose scope the compiler left open (an eval's code, or a function with an eval of
/// its own): the row's miss is the probe (`name_probe`), which asks the general path where the name lands and
/// then settles the record (`settle_name_record`).
pub(crate) const FLAG_PROBE: u8 = 13;
/// `FLAG` of a loop site's backward jump (`dispatch_fast::loop_jump_row`): the jump row takes the jump while the
/// site warms up; past that, or out of fuel, the site's body (`loop_jump_miss`) runs.
pub(crate) const FLAG_LOOP: u8 = 14;
/// `FLAG` of a `LoadCapture` whose walk settled on a root binding (`load_capture_walk_miss`): its row decodes
/// the read as a root read (`Operation::rooted`), which the row's reads answer as the walk does.
pub(crate) const FLAG_ROOT: u8 = 15;
/// `FLAG` of a local read of a keeping activation's `arguments` binding that a forwarding call passes on
/// (`CallForwardingArguments` after it): the row answers the unmaterialized marker (`kept_arguments_binding`).
pub(crate) const FLAG_KEPT_MARKER: u8 = 17;
/// `FLAG` of a local read of a keeping activation's `arguments` binding the activation makes into an object
/// at its last read (`KeptArguments::Passes`): the row answers that object (`kept_arguments_binding`).
pub(crate) const FLAG_KEPT_OBJECT: u8 = 18;
/// `FLAG` of a two-operand arithmetic record (`Binary`, `NumericAdd`, `NumericMultiply`) whose operands
/// are both registers (`specialize_register_operands`): the row reads them without testing their tags.
pub(crate) const FLAG_REGISTERS: u8 = 19;
/// `LaneFields`' `FLAG` for a record whose row completes its result itself (`returning_row`).
pub(crate) const FLAG_COMPLETING: u8 = 20;
/// `FLAG` of a two-operand arithmetic record (`Binary`, `NumericAdd`) whose `a` names a numeric local target's
/// frame slot: the row computes into that register number, moves the value to the slot and puts the register
/// back (`numeric_local_slot`, as `Vm::run_row_completed`). Other rows' `FLAG`s are site facts (21 is `HELD_OTHER_THIS`).
pub(crate) const FLAG_LOCAL_RESULT: u8 = 21;
pub(crate) const fn local_result_site(op: u16, flag: u8) -> bool { flag == FLAG_LOCAL_RESULT && (op == quench_runtime::staged::BINARY_ROW || op == quench_runtime::staged::NUMERIC_ADD_ROW) }

/// Whether opcode `op`'s lane handler is its staged row (`generated_row`): a row that falls through,
/// of the flow family or one the catalog marks `ROW_HANDLER`. Derived from the catalog, so a row
/// that joins gets its handler with no line written here.
/// Whether opcode `op`'s row defines the carried accumulator: its record's `a` is its result
/// register, and its miss takes the general step, which carries the result on
/// (`Carried::stepped`). A capture read's miss walks the scopes and requickens its record to
/// handlers that carry none, and a local row defines none.
pub(crate) const fn row_produces(op: Op) -> bool {
    matches!(op.field_layout(quench_runtime::bytecode::InstructionField::A), quench_runtime::bytecode::FieldLayout::ResultRegister)
        && !matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Local))
        && matches!(quench_runtime::staged::miss(op), quench_runtime::staged::Miss::General)
}

pub(crate) const fn admits_row(op: Op) -> bool {
    // A suspension point's lane handler is its suspension row (`generator_yields::suspend_handler`),
    // which parks the activation: the general step it would miss to cannot suspend in place.
    !op.traits().has(quench_runtime::bytecode::Traits::SUSPENDS)
    && (matches!(op.control_flow_layout(), quench_runtime::bytecode::ControlFlowLayout::Fallthrough) || returns_raw_row(op))
        && (matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Flow))
            || op.traits().has(quench_runtime::bytecode::Traits::ROW_HANDLER))
}

/// Whether opcode `op` is a raw return's terminal row (`staged::raw_representation` on a `Terminal`
/// flow): its `Return` completes the Wasm activation through `Frame::return_raw`, so the row runs in the
/// lane with no hand handler. A JavaScript `Return` is not one: its completion is `Frame::ret`, and its miss `return_general_in_lane`.
pub(crate) const fn returns_raw_row(op: Op) -> bool {
    matches!(op.control_flow_layout(), quench_runtime::bytecode::ControlFlowLayout::Terminal)
        && quench_runtime::staged::raw_representation(op)
}

/// The window scope `FLAG` reads through (`ScopeReads`), for a row of a window whose names resolve
/// through its scope; `None` for any other row. The closure's function and window register count are
/// the record's (`environment_window_fields`), which a name or store row does not read.
#[inline(always)]
pub(super) fn scope_reads<const FLAG: u8>(cx: *mut LaneContext, ip: super::super::Ip, i: &LaneInstruction) -> Option<ScopeReads> {
    if !matches!(FLAG, FLAG_SCOPE | FLAG_SCOPE_ENVIRONMENT | FLAG_WINDOW_CLOSURE) {
        return None;
    }
    let (function, window) = super::super::environment_window_fields(i);
    let closure: unsafe fn(*mut (), Registers, super::super::Ip, u32, u16) -> Option<Value> = if FLAG == FLAG_WINDOW_CLOSURE {
        super::super::window_closure_into
    } else {
        super::super::scoped_names::scoped_closure_into
    };
    Some(ScopeReads {
        context: cx.cast(), ip, function: function as u32, window, site: i.c,
        name: super::super::scoped_names::scoped_name_into,
        store: super::super::scoped_names::scoped_store_into,
        local: super::super::scoped_names::scoped_local_store_into,
        closure,
    })
}

/// The frame `generated_row` steps opcode `OP`'s row over: the register file and the carried view, and
/// the running frame's local slots where the row is a local one (`Decoder::Local`).
/// The carried accumulator stands for the record's field B alone (`LaneFrame::accumulated`).
#[inline(always)]
pub(super) fn row_frame<const OP: u16, const ACC: u8, const FLAG: u8>(cx: *mut LaneContext, r: Registers, ip: super::super::Ip, i: &LaneInstruction, view: Carried) -> LaneFrame<ACC> {
    let mut frame = row_frame_of::<OP, ACC, FLAG>(cx, r, ip, i, view);
    if ACC == ACC_B {
        // Field B's register as the row decodes it: an operand or a field base names its
        // register within its encoding.
        use quench_runtime::bytecode::FieldLayout as L;
        frame.accumulated = match LaneFields::<OP>::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::B) {
            L::Operand | L::NumericIndexOperand => quench_runtime::bytecode::Operand(i.b).register_index(),
            L::FieldBase => quench_runtime::bytecode::FieldBase(i.b).register_index(),
            _ => Some(i.b),
        }.unwrap_or(NO_ACCUMULATOR);
    }
    frame
}

/// A generic row's pure binary (`binary_values`), out of line: inlined, it grew the frame of a fused loop test's hot path.
#[inline(never)] pub(super) unsafe fn generic_binary_values(context: *mut (), operator: u32, left: Value, right: Value) -> Option<Value> { unsafe { super::super::binary_values(context.cast(), operator, left, right) } }
