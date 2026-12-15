//! The frame of a literal row (`RowStep::Literal`): the register file, the carried accumulator and the lane
//! context its allocations and element definitions are made in, and nothing else of the lane frame.

use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::AllocationFrame;
use quench_runtime::staged::lifetime::Placed;

/// The `Frame` steps of a value frame (`LiteralFrame`, `OperatorFrame`): a value carries no `this`, its fact is
/// boxed, and its constants, branches and booleans are the row's own. Each frame names its `read` and `truthiness`.
macro_rules! value_frame_steps {
    () => {
        type Fact = Boxing;
        type Control = LaneControl;

        #[inline]
        fn fact(&self, _register: Register) -> Boxing {
            Boxing::Value
        }

        #[inline(always)]
        fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, fact: Boxing) {
            self.registers.set(register, fact.boxed(value, false));
        }

        /// A value row reads no `this`: the frame holds none.
        #[inline(always)]
        fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
            Value::DELETED.to_bits()
        }

        #[inline(always)]
        fn define_this(&mut self, stage: &mut Concrete<Arenas>, destination: Register, this: u64) {
            self.write(stage, destination, this, Boxing::Value);
        }

        #[inline(always)]
        fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, Boxing) {
            (constant.value.to_bits(), Boxing::Value)
        }

        #[inline(always)]
        fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> LaneControl {
            LaneControl::branch(condition)
        }

        #[inline]
        fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> LaneControl {
            LaneControl::Edge(Edge::Target)
        }

        #[inline(always)]
        fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, Boxing) {
            (Value::boolean(condition).to_bits(), Boxing::Value)
        }
    };
}

/// The proof of the allocation the running record `ip` makes: the running function's view's own copy, by the record's pc
/// (`LaneView::placed_at`). `None`, the collector's arena, where the view holds none.
///
/// # Safety
/// `cx` is the running lane's context and `ip` a record of its running view.
#[inline(always)]
unsafe fn allocation_placed<'a>(cx: *mut LaneContext, ip: super::super::Ip) -> Option<&'a Placed> {
    let function = super::super::running_function_in_lane(cx);
    // SAFETY: the context's views outlive the lane run.
    let view = unsafe { super::super::own_view_in_lane(cx, function) }?;
    // SAFETY: `ip` is a record of the running view.
    let pc = unsafe { super::super::record_pc(cx, ip) } as u32;
    // SAFETY: no publication runs during a lane run, so the view's proofs hold.
    unsafe { view.placed_at(pc) }
}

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
        &mut read_stage(cx),
        &mut frame,
        operation,
    )
}

impl<const ACC: u8, const FLAG: u8> Frame<Concrete<Arenas>> for LiteralFrame<ACC, FLAG> {
    value_frame_steps!();

    #[inline(always)]
    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        carried_value::<ACC>(self.registers, self.view, self.accumulated, register).to_bits()
    }

    #[inline(always)]
    fn truthiness(&mut self, stage: &mut Concrete<Arenas>, register: Register) -> Option<bool> {
        Value::from_bits(self.read(stage, register)).truthiness()
    }
}

impl<const ACC: u8, const FLAG: u8> AllocationFrame<Concrete<Arenas>> for LiteralFrame<ACC, FLAG> {
    /// The value made in the lane context (`allocation_in_lane`); a window's closure over the window's scope
    /// (`ScopeReads::closure`).
    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        // SAFETY: the record is the running row's.
        let scope = scope_reads::<FLAG>(self.cx, self.ip, unsafe { &*self.ip });
        // SAFETY: the lane context is the running row's, and the scope was read for its record.
        let value = unsafe { allocation_value(scope, self.cx, self.registers, allocation) }?;
        // Only the placed form looks its proof up; the collector's form places nothing.
        // SAFETY: the lane context and record are the running row's.
        let placed = if FLAG == super::FLAG_PLACED { unsafe { allocation_placed(self.cx, self.ip) } } else { None };
        // SAFETY: the lane context is the running row's.
        let value = unsafe { vm(self.cx) }.place_allocated(placed, value);
        self.registers.set(destination, value);
        Some(value.to_bits())
    }

    /// The VM's definition into the literal's fresh hole (`define_element_in_lane`).
    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        array: u64,
        index: u32,
        value: u64,
    ) -> Option<()> {
        // SAFETY: the lane context is the running row's.
        unsafe { define_element_in_lane(self.cx, array, index, value) }.then_some(())
    }
}
