//! The frame of an operator row (`RowStep::Arith`, `RowStep::Number`, a comparison jump) and of an element read:
//! the register file, the carried accumulator, the record's operand reads and the lane context its pure operators,
//! steady decisions, `typeof` names and array records are answered in, and nothing else of the lane frame.

use super::*;

/// The frame an operator row steps over (`operator_frame`, `OperatorFrame::step`): the operator capability
/// `step_arith` names (`ArithFrame`, `lane_arith_frame!`) and the register reads and writes beneath it.
pub(super) struct OperatorFrame<const ACC: u8> {
    registers: Registers,
    view: Carried,
    /// The register the carried accumulator stands for (`accumulated_register`).
    accumulated: u16,
    /// The constants and plain locals the record's operands name (`operand_reads`).
    pub(super) reads: Reads,
    /// The record whose feedback byte an arithmetic row notes where it leaves int32 (`notes_number_operands`).
    feedback: Option<(*mut LaneContext, super::super::Ip)>,
    /// Every register operand the record reads is an int32 its view proved (a proven comparison's form).
    pub(super) operands_int: bool,
    /// Every register operand the record reads was guarded as a double (`OPERANDS_FLOAT64`).
    pub(super) operands_float: bool,
    /// The lane's pure operators answer what the words refuse (`operators`); a steady form that widens to its
    /// next form on a refusal leaves them out.
    pub(super) general: bool,
    /// The lane context the row's pure operators, steady decisions and `typeof` names are answered in.
    cx: *mut LaneContext,
}

/// Whether opcode `op`'s row is an operator row, which steps over its own frame (`operator_frame`): a `Binary` or
/// `Unary` (`RowStep::Arith`), a number row (`RowStep::Number`), or a comparison jump, whose `CompareJump` the
/// arithmetic step runs.
pub(crate) const fn operator_frame_row(op: Op) -> bool {
    use quench_runtime::staged::RowStep as R;
    matches!(quench_runtime::staged::row_step(op), R::Arith | R::Number)
        || quench_runtime::staged::compare_jump(op)
}

/// Whether opcode `op`'s row is an element row (`Decoder::Element`), which steps over the operator frame
/// (`OperatorFrame::step_element`): its host fallback is its miss sibling (`get_index_miss` / `set_index_miss`).
pub(crate) const fn element_row(op: Op) -> bool {
    matches!(
        op.staged(),
        Some(quench_runtime::bytecode::Decoder::Element)
    )
}

/// The frame of opcode `OP`'s operator row at the record `ip`: its operands unproved, noting operand
/// feedback at `ip` where `notes`.
#[inline(always)]
pub(super) fn operator_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
    notes: bool,
) -> OperatorFrame<ACC> {
    OperatorFrame {
        registers: r,
        view,
        // SAFETY: `ip` is the running record.
        accumulated: accumulated_register::<OP, ACC>(unsafe { &*ip }),
        reads: operand_reads::<OP>(cx),
        feedback: notes.then_some((cx, ip)),
        operands_int: false,
        operands_float: false,
        general: true,
        cx,
    }
}

/// The constants and plain locals opcode `OP`'s operands may name (`Reads::of_jump`): none for a value row (`Unary`,
/// `IncDec`, `ToNumeric`), whose operands are registers, as the lane frame's value rows read them.
#[inline(always)]
fn operand_reads<const OP: u16>(cx: *mut LaneContext) -> Reads {
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Value)
        )
    } {
        Reads::NONE
    } else {
        Reads::of_jump(cx, None)
    }
}

impl<const ACC: u8> OperatorFrame<ACC> {
    /// Opcode `OP`'s operator row stepped over this frame: `step_number` for a number row, else `step_arith`.
    #[inline(always)]
    pub(super) fn step<const OP: u16>(
        &mut self,
        operation: Operation<u64, ()>,
    ) -> Step<u64, LaneControl> {
        use quench_runtime::staged::RowStep as R;
        let stage = &mut Concrete::new(std::ptr::null());
        if const {
            matches!(
                quench_runtime::staged::row_step(LaneFields::<OP>::OPCODE),
                R::Number
            )
        } {
            quench_runtime::staged::step_number(stage, self, operation)
        } else {
            quench_runtime::staged::step_arith(stage, self, operation)
        }
    }

    /// The element read's step over this frame (`step_element`).
    #[inline(always)]
    pub(super) fn step_element(&mut self, operation: Operation<u64, ()>) -> Step<u64, LaneControl> {
        quench_runtime::staged::step_element(&mut Concrete::new(std::ptr::null()), self, operation)
    }

    /// The value of `register` as the row reads it: a proven int32 operand re-tagged (`LaneFrame::read_value`), else
    /// the carried accumulator for the register it stands for.
    #[inline(always)]
    fn read_value(&self, register: Register) -> Value {
        if self.operands_int {
            let value = carried_value::<ACC>(self.registers, self.view, self.accumulated, register);
            return Value::integer(value.to_bits() as u32 as i32);
        }
        carried_value::<ACC>(self.registers, self.view, self.accumulated, register)
    }

    /// The lane's pure operators, unless the row widens instead (`general`).
    #[inline(always)]
    fn operators(&self) -> Option<*mut LaneContext> {
        self.general.then_some(self.cx)
    }

    /// An operator row always carries the lane's steady decisions.
    #[inline(always)]
    fn decisions(&self) -> Option<Decisions> {
        Some(Decisions(self.cx))
    }

    #[inline(always)]
    fn operands_int(&self) -> bool {
        self.operands_int
    }

    #[inline(always)]
    fn operands_float(&self) -> bool {
        self.operands_float
    }
}

lane_arith_frame!(OperatorFrame);

impl<const ACC: u8> Frame<Concrete> for OperatorFrame<ACC> {
    type Fact = Boxing;
    type Control = LaneControl;

    #[inline(always)]
    fn fact(&self, _register: Register) -> Boxing {
        Boxing::Value
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        self.read_value(register).to_bits()
    }

    #[inline(always)]
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, fact: Boxing) {
        self.registers.set(register, fact.boxed(value, false));
    }

    /// An operator row reads no `this`: the frame holds none.
    #[inline(always)]
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        Value::DELETED.to_bits()
    }

    #[inline(always)]
    fn define_this(&mut self, stage: &mut Concrete, destination: Register, this: u64) {
        self.write(stage, destination, this, Boxing::Value);
    }

    #[inline(always)]
    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Boxing) {
        (constant.value.to_bits(), Boxing::Value)
    }

    /// The truth its word decides; a string's or another cell's is the row's miss, as the lane frame without a
    /// heap leaves it.
    #[inline(always)]
    fn truthiness(&mut self, _stage: &mut Concrete, register: Register) -> Option<bool> {
        self.read_value(register).truthiness()
    }

    #[inline(always)]
    fn branch(&mut self, _stage: &mut Concrete, condition: bool) -> LaneControl {
        LaneControl::branch(condition)
    }

    #[inline(always)]
    fn jump(&mut self, _stage: &mut Concrete) -> LaneControl {
        LaneControl::Edge(Edge::Target)
    }

    #[inline(always)]
    fn boolean(&mut self, _stage: &mut Concrete, condition: bool) -> (u64, Boxing) {
        (Value::boolean(condition).to_bits(), Boxing::Value)
    }

    /// The `typeof` kind of the heap value `word` (`type_of_in_lane`).
    #[inline(always)]
    fn type_of(
        &mut self,
        _stage: &mut Concrete,
        word: u64,
    ) -> Option<quench_runtime::staged::value::TypeofKind> {
        // SAFETY: the running lane's context, live for the row's step.
        unsafe { type_of_in_lane(self.cx, Value::from_bits(word)) }
    }

    /// The interned `typeof` result string of the name index `name` (`typeof_string_in_lane`).
    #[inline(always)]
    fn typeof_string(&mut self, _stage: &mut Concrete, name: u64) -> Option<(u64, Boxing)> {
        // SAFETY: as `type_of`.
        unsafe { typeof_string_in_lane(self.cx, name) }.map(|text| (text.to_bits(), Boxing::Value))
    }

    /// `value instanceof constructor` by the steady decision (`Decisions::instance`).
    #[inline(always)]
    fn instance_of(&mut self, _stage: &mut Concrete, value: u64, constructor: u64) -> Option<bool> {
        self.decisions()?
            .instance(Value::from_bits(value), Value::from_bits(constructor))
    }

    /// The live object record table an `instanceof` walk addresses.
    #[inline(always)]
    fn object_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        self.decisions()?.records()
    }
}

/// An element read plans no property access.
impl<const ACC: u8> quench_runtime::staged::PropertyFrame<Concrete> for OperatorFrame<ACC> {
    type Plans = quench_runtime::staged::NoPlans;

    fn plans(&self) -> quench_runtime::staged::NoPlans {
        quench_runtime::staged::NoPlans
    }

    /// The host read is the row's miss sibling.
    #[inline(always)]
    fn reads_index_host(&self) -> bool {
        false
    }
}

/// An element row addresses the lane heap's array records, gates stores through its heap, and
/// reads every backing in place, as values.
impl<const ACC: u8> quench_runtime::staged::ElementFrame<Concrete> for OperatorFrame<ACC> {
    /// The live array record table of the lane's heap.
    #[inline(always)]
    fn array_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        // SAFETY: the running lane's context and heap, live for the row.
        Some(unsafe { vm(self.cx) }.heap_reads().live_array_records() as u64)
    }

    /// The held index-free chain proof's word (`LaneContext::index_free_chain`).
    #[inline(always)]
    fn index_free_chain(&mut self, _stage: &mut Concrete) -> Option<u64> {
        // SAFETY: `self.cx` and its cached TLS cell pointer are live for the running thread.
        Some(unsafe { *(*self.cx).binding.index_free_chain })
    }

    /// The live object record table of the lane's heap, where a direct object's elements live.
    #[inline(always)]
    fn indexed_object_records(&mut self, _stage: &mut Concrete) -> Option<u64> {
        // SAFETY: as in `array_records`.
        Some(unsafe { vm(self.cx) }.heap_reads().live_object_records() as u64)
    }

    #[inline(always)]
    fn reads_any_backing(&self) -> bool {
        true
    }

    #[inline(always)]
    fn typed_values(&self) -> bool {
        true
    }

    /// The array's write barrier admits `value` unlogged (`Heap::array_store_unlogged`).
    #[inline(always)]
    fn array_store_gate(
        &mut self,
        _stage: &mut Concrete,
        base: u64,
        value: u64,
        _miss: (),
    ) -> Option<()> {
        // SAFETY: as `array_records`.
        unsafe { vm(self.cx) }
            .heap_reads()
            .array_store_unlogged(Value::from_bits(base), Value::from_bits(value))
            .then_some(())
    }
}
