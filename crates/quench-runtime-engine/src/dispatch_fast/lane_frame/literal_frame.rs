//! The frame of a literal row (`RowStep::Literal`): the register file, the carried accumulator and the lane
//! context its allocations and element definitions are made in, and nothing else of the lane frame.

use super::*;
use quench_runtime::staged::AllocationFrame;

/// The frame a literal row steps over (`literal_step`): the allocation capability the literal step names
/// (`AllocationFrame`) and the register reads and writes beneath it. A closure made in a window whose names
/// resolve through its scope (`FLAG`, `scope_reads`) is made over that scope, at the record `ip`.
struct LiteralFrame<const ACC: u8, const FLAG: u8> {
    registers: Registers,
    view: Carried,
    /// The register the carried accumulator stands for (`accumulated_register`).
    accumulated: u16,
    cx: *mut LaneContext,
    ip: super::super::Ip,
}

/// Whether opcode `op`'s row is a literal row, which steps over its own frame (`literal_step`).
pub(crate) const fn literal_row(op: Op) -> bool {
    matches!(
        quench_runtime::staged::row_step(op),
        quench_runtime::staged::RowStep::Literal
    )
}

/// The step of opcode `OP`'s literal row (`RowStep::Literal`) at the record `ip`, over its own frame.
#[inline(always)]
pub(crate) fn literal_step<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    let mut frame = LiteralFrame::<ACC, FLAG> {
        registers: r,
        view,
        // SAFETY: `ip` is the running record.
        accumulated: accumulated_register::<OP, ACC>(unsafe { &*ip }),
        cx,
        ip,
    };
    quench_runtime::staged::step_literal(
        &mut Concrete::new(std::ptr::null()),
        &mut frame,
        operation,
    )
}

impl<const ACC: u8, const FLAG: u8> Frame<Concrete> for LiteralFrame<ACC, FLAG> {
    type Fact = Boxing;
    type Control = LaneControl;

    #[inline(always)]
    fn fact(&self, _register: Register) -> Boxing {
        Boxing::Value
    }

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        carried_value::<ACC>(self.registers, self.view, self.accumulated, register).to_bits()
    }

    #[inline(always)]
    fn write(&mut self, _stage: &mut Concrete, register: Register, value: u64, fact: Boxing) {
        self.registers.set(register, fact.boxed(value, false));
    }

    /// A literal row reads no `this`: the frame holds none.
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

    #[inline(always)]
    fn truthiness(&mut self, stage: &mut Concrete, register: Register) -> Option<bool> {
        Value::from_bits(self.read(stage, register)).truthiness()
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
}

impl<const ACC: u8, const FLAG: u8> AllocationFrame<Concrete> for LiteralFrame<ACC, FLAG> {
    /// The value made in the lane context (`allocation_in_lane`); a window's closure over the window's scope
    /// (`ScopeReads::closure`).
    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        // SAFETY: the record and the lane context are the running row's.
        let value = match (
            scope_reads::<FLAG>(self.cx, self.ip, unsafe { &*self.ip }),
            &allocation,
        ) {
            (Some(scope), Allocation::Closure { .. }) => unsafe {
                if scope.window_closure {
                    crate::dispatch_fast::window_closure_into(
                        scope.context,
                        self.registers,
                        scope.ip,
                        scope.function,
                        scope.window,
                    )
                } else {
                    crate::dispatch_fast::scoped_names::scoped_closure_into(
                        scope.context,
                        self.registers,
                        scope.ip,
                        scope.function,
                        scope.window,
                    )
                }
            },
            _ => unsafe { allocation_in_lane(self.cx, self.registers, allocation) },
        }?;
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    /// The VM's definition into the literal's fresh hole (`define_element_in_lane`).
    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut Concrete,
        array: u64,
        index: u32,
        value: u64,
    ) -> Option<()> {
        // SAFETY: the lane context is the running row's.
        unsafe { define_element_in_lane(self.cx, array, index, value) }.then_some(())
    }
}
