//! Straight-line Wasm runs that one lane record executes with their vectors unboxed.
//!
//! A register holds a vector as a boxed cell (`Heap::alloc_v128`), so each SIMD record
//! reads its operands through the heap and allocates its result. Within a run of vector,
//! address and i32 instructions the view fixes which registers hold vectors: the run's
//! record (`vector_region_row`) keeps each one unboxed in a bank slot named by its
//! register, enters a register into the bank where the run first reads it, and boxes it
//! back only where liveness still reads it: after the run, and before a record the general
//! path must execute (a trap, or memory the lane cannot borrow). A constant the run loads is
//! written to its register only where a slot read or liveness needs it.
//!
//! Each record computes its staged row: its `Operation`, decoded once when the region is
//! built, runs on a `RegionFrame` (`staged::step_out_of_line` and the Wasm row entries). The frame reads
//! and writes the bank for the vector registers and the register file for the rest. A record
//! no staged row answers keeps its own computation (`Step::Lanes`, `VectorMove`,
//! `VectorConstant`, `Load`, `Store`). Every other record of the run keeps its own handler, so
//! control arriving inside the run runs it as before.

use super::*;
use quench_runtime::staged::Arenas;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::compile::liveness::RegisterSet;
use quench_runtime::staged;
use std::convert::Infallible;

/// The registers a bank names: liveness' width, which every region register lies within.
const BANK_REGISTERS: usize = RegisterSet::BITS as usize;

/// The fewest vector instructions a run needs to become a region: its record then saves at
/// least one boxed result and one operand read per instruction, against one entry.
const REGION_MIN_VECTORS: usize = 2;

use quench_runtime::vm::engine_types::Leave;

use quench_runtime::vm::engine_types::Place;

use quench_runtime::vm::engine_types::Step;

use quench_runtime::vm::engine_types::I32Right;

use quench_runtime::vm::engine_types::Row;

pub(crate) use quench_runtime::vm::engine_types::VectorRegion;

type Bank = [std::mem::MaybeUninit<u128>; BANK_REGISTERS];

/// The vector at `address` of `memory`, when all its bytes lie within the memory.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn vector_bytes(
    memory: MemoryView,
    address: u64,
) -> Option<*mut [u8; quench_runtime::wasm::V128_BYTES]> {
    // The view's reach is the length less the widest direct access (`MemoryView::new`).
    // SAFETY: a Wasm view's reach is set.
    let last = unsafe { memory.reach.get() } as i64 + WIDEST_DIRECT_ACCESS as i64
        - quench_runtime::wasm::V128_BYTES as i64;
    (last >= 0 && address <= last as u64).then(|| {
        // SAFETY: the vector ends at or before the memory's end.
        unsafe { memory.bytes.add(address as usize).cast() }
    })
}

/// The register frame a run's staged rows run on. The bank holds the vector registers the run
/// has unboxed, which the builder enters before any row reads them; the register file holds
/// the rest. The memory is the view's, which the run's admitted accesses address.
struct RegionFrame<'a> {
    bank: &'a mut Bank,
    registers: Registers,
    reads: quench_runtime::vm::tier_queries::HeapReads<'a>,
    memory: MemoryView,
    integers: quench_runtime::value::IntegerEncoding,
}

impl staged::Frame<staged::Concrete<Arenas>> for RegionFrame<'_> {
    type Fact = ();
    type Control = Infallible;

    fn fact(&self, _register: Register) {}

    fn read(&mut self, _stage: &mut staged::Concrete<Arenas>, register: Register) -> u64 {
        self.registers.get(register).to_bits()
    }

    fn write(&mut self, _stage: &mut staged::Concrete<Arenas>, register: Register, value: u64, _fact: ()) {
        self.registers.set(register, Value::from_bits(value));
    }

    /// The region's activation holds no `this` of its own: a run has no `LoadThis`.
    fn this(&mut self, _stage: &mut staged::Concrete<Arenas>) -> u64 {
        Value::DELETED.to_bits()
    }

    fn define_this(&mut self, _stage: &mut staged::Concrete<Arenas>, destination: Register, this: u64) {
        self.registers.set(destination, Value::from_bits(this));
    }

    fn constant(&mut self, _stage: &mut staged::Concrete<Arenas>, constant: staged::Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }

    /// A run holds no truth test: its rows decide no condition from a heap value.
    fn truthiness(&mut self, _stage: &mut staged::Concrete<Arenas>, _register: Register) -> Option<bool> {
        None
    }

    fn branch(&mut self, _stage: &mut staged::Concrete<Arenas>, _condition: bool) -> Infallible {
        unreachable!("a run holds no conditional jump")
    }

    fn jump(&mut self, _stage: &mut staged::Concrete<Arenas>) -> Infallible {
        unreachable!("a run holds no jump")
    }

    fn boolean(&mut self, _stage: &mut staged::Concrete<Arenas>, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }
}

/// A Wasm scalar read straight from the register file: the one body both the region and the lane
/// frame run (`WasmFrame::wasm_read`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn wasm_read_in(registers: &Registers, register: Register, rep: staged::WasmRep) -> Option<u64> {
    let value = registers.get(register);
    Some(match rep {
        staged::WasmRep::Int32 => u64::from(value.as_int()? as u32),
        staged::WasmRep::Bits64 => value.bits64()?,
        staged::WasmRep::RawBits64 | staged::WasmRep::Tagged => value.to_bits(),
    })
}

/// Define `register` with a Wasm scalar `word` in `rep`'s representation: the one body both the
/// region and the lane frame run (`WasmFrame::wasm_write`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn wasm_write_in(
    registers: &mut Registers,
    integers: &quench_runtime::value::IntegerEncoding,
    register: Register,
    word: u64,
    rep: staged::WasmRep,
) -> Option<u64> {
    let value = match rep {
        staged::WasmRep::Int32 => integers.encode(word as u32 as i32),
        staged::WasmRep::Bits64 => Value::from_bits64(word)?,
        staged::WasmRep::RawBits64 | staged::WasmRep::Tagged => Value::from_bits(word),
    };
    registers.set(register, value);
    Some(value.to_bits())
}

impl staged::WasmFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {
    fn wasm_read(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        register: Register,
        rep: staged::WasmRep,
    ) -> Option<u64> {
        wasm_read_in(&self.registers, register, rep)
    }

    fn wasm_write(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        register: Register,
        word: u64,
        rep: staged::WasmRep,
    ) -> Option<u64> {
        wasm_write_in(&mut self.registers, &self.integers, register, word, rep)
    }

    /// The 16 bytes of the vector `register` holds in the bank, which the builder entered before
    /// the row reads it.
    fn vector(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        register: Register,
    ) -> Option<[u8; quench_runtime::wasm::V128_BYTES]> {
        // SAFETY: the builder enters every register a row reads as a vector before the row runs.
        Some(unsafe { self.bank[register.index()].assume_init() }.to_le_bytes())
    }

    /// The 16 bytes of the v128 constant `constant` names.
    fn vector_constant(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        constant: staged::Constant,
    ) -> Option<[u8; quench_runtime::wasm::V128_BYTES]> {
        self.reads.v128(constant.value)
    }

    /// Define `register` with the vector `bytes` in the bank. No tagged word is made: the run
    /// reads the vector from the bank, so the word the row answers is a placeholder.
    fn set_vector(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        register: Register,
        bytes: [u8; quench_runtime::wasm::V128_BYTES],
    ) -> Option<u64> {
        self.bank[register.index()].write(u128::from_le_bytes(bytes));
        Some(0)
    }

    /// The memory an admitted effective address names: the run's view, memory32 as admitted
    /// (`admit`). Its bytes are the view's bytes; the register names the same memory.
    fn wasm_memory(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        _register: Register,
    ) -> Option<(&mut [u8], bool)> {
        // SAFETY: the view was resolved in this lane run, and this frame holds no other borrow of it.
        let (bytes, length) = unsafe { self.memory.extent() };
        if length == 0 {
            return Some((Default::default(), false));
        }
        // SAFETY: as above; the view's bytes are `length` long.
        Some((
            unsafe { std::slice::from_raw_parts_mut(bytes, length) },
            false,
        ))
    }
}

impl staged::EnvironmentFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}
impl staged::HostStepFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}

impl staged::GlobalFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}

impl staged::CallFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {
    const CALL_FORMS: staged::plan::CallForms = staged::plan::CallForms::Helper;
}

impl staged::PropertyFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {
    type Plans = staged::NoPlans;

    fn plans(&self) -> staged::NoPlans {
        staged::NoPlans
    }
}

impl staged::ElementFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}

/// The numeric operands of a run: its rows read none, since a run's numeric work is its Wasm
/// rows and its moves, which read the register file through `Frame`.
impl staged::AllocationFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}

impl staged::ArithFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {
    type Number = quench_edge::Value<quench_edge::Number>;

    fn int_operand(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<staged::Int32<u64>> {
        None
    }
    fn number_operand(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<staged::Float64<u64>> {
        None
    }
    fn prove_number(
        &mut self,
        _stage: &mut staged::Concrete<Arenas>,
        _register: Register,
        _miss: (),
    ) -> Option<Self::Number> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl staged::NumericFrame<staged::Concrete<Arenas>> for RegionFrame<'_> {}

/// The staged row of `operation` on the run's frame: the Wasm vector, integer and access rows by
/// their own entries, every other row out of line (`staged::step_out_of_line`), so the region
/// loop does not inline the interpreter's whole row dispatch.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn run_row(
    stage: &mut staged::Concrete<Arenas>,
    frame: &mut RegionFrame<'_>,
    operation: Row,
) -> staged::Step<u64, Infallible> {
    match operation {
        Row::WasmVector(_) => staged::step_wasm_vector(stage, frame, operation),
        Row::WasmInt(_) => staged::step_wasm_int(stage, frame, operation),
        Row::WasmAccess(_) => staged::step_wasm_access(stage, frame, operation),
        _ => staged::step_out_of_line(stage, frame, operation),
    }
}

#[quench_macros::ext(VectorRegionOps1)]
impl VectorRegion {
    pub(crate) fn first(&self) -> usize {
        self.first
    }

    /// Box the registers of `leave` from the bank.
    #[cold]
    fn box_out(&self, leave: Leave, bank: &Bank, vm: &mut Vm, r: Registers) {
        for &register in &self.spills[leave.start as usize..leave.end as usize] {
            // SAFETY: a leaving set names registers the bank holds there.
            let bits = unsafe { bank[usize::from(register)].assume_init() };
            r.set(Register::from_raw(register), vm.allocate_v128(bits.to_le_bytes()));
        }
        note_allocation(vm);
    }

    /// Run the steps; `Err(at)` names the record the general path executes, once the
    /// registers it may read hold their values.
    #[inline]
    fn run(
        &self,
        vm: &mut Vm,
        r: Registers,
        memory: MemoryView,
        integers: quench_runtime::value::IntegerEncoding,
        may_loop: bool,
        below_floor: impl Fn() -> bool,
    ) -> Result<(), u32> {
        let mut exec = Exec::new(self, vm, r, memory, integers);
        loop {
            for step in &self.steps {
                exec.step(step)?;
            }
            if !self.back_edge_taken(r, may_loop, &below_floor) {
                break;
            }
            exec.repeat();
        }
        exec.finish(self.end);
        Ok(())
    }

    /// Whether the run's own back edge takes another iteration: `may_loop` admits it, the loop's
    /// comparison holds, and no safepoint is due (`below_floor`).
    fn back_edge_taken(
        &self,
        r: Registers,
        may_loop: bool,
        below_floor: &impl Fn() -> bool,
    ) -> bool {
        let Some(looping) = self.looping.filter(|_| may_loop) else {
            return false;
        };
        let right = match looping.right {
            I32Right::Register(register) => r.i32(register),
            I32Right::Immediate(value) => value,
        };
        looping.comparison.evaluate(r.i32(Register::from_raw(looping.left)), right) == Ok(1) && !below_floor()
    }
}

lane_handler! {
    /// A vector region (`VectorRegion`): its run of records as one, each by its staged row
    /// (`run_row`), continuing after them, or at the record the run leaves at, by its general step.
    fn vector_region_row<>(cx, r, ip, i, view) {
        // SAFETY: the view owns the region its record names (`LaneView::vector_regions`).
        let region = unsafe { &*i.vector_region() };
        let vm = unsafe { vm(cx) };
        // A run that credits back edges to the Wasm tier (`LaneContext::backedges_left`)
        // leaves them to the closing jump.
        let may_loop = unsafe { (*cx).backedges_left }.is_none();
        if let Err(at) = region.run(vm, r, view.memory, view.integers, may_loop, || {
            // A loop iteration is a backward jump: it spends fuel as one would, leaving the
            // jump that spends the last unit (`script_fuel_out`) to the record itself.
            // SAFETY: the context outlives the lane run.
            unsafe { if (*cx).fuel == 0 { true } else { (*cx).fuel -= 1; false } }
        }) {
            // The record the run left at runs by its general step (`general_step`), in the lane.
            // SAFETY: `at` is a record of the run.
            resume!(cx, crate::dispatch_fast::general_step(cx, r, unsafe { ip.add(at as usize) }, view))
        }
        let acc = if region.acc == NO_ACCUMULATOR { view.acc } else { Slot::of(r.get(Register::from_raw(region.acc))) };
        // SAFETY: a run ends before its function's terminator.
        next!(cx, r, unsafe { ip.add(region.records) }, Carried { acc, ..view })
    }
}

/// The handler of a region's first record.
pub(crate) fn region_handler() -> LaneRow {
    lane_row!(vector_region_row)
}

#[path = "vector_region/exec.rs"]
mod exec;
use exec::Exec;

// What an admitted instruction is to a run: the admission decision, with the record's staged
// operation decoded once (`decode_row`) where a row computes it.

#[path = "vector_region/plan.rs"]
mod plan;
#[cfg(feature = "lane")]
pub(crate) use plan::vector_regions;

#[cfg(test)]
#[path = "vector_region/tests.rs"]
mod tests;
