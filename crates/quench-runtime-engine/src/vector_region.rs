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

use quench_runtime::vm::engine_types::I32Right;

use quench_runtime::vm::engine_types::Row;

use quench_runtime::vm::engine_types::Step;

pub(crate) use quench_runtime::vm::engine_types::VectorRegion;

type Bank = [std::mem::MaybeUninit<u128>; BANK_REGISTERS];

/// The vector at `address` of `memory`, when all its bytes lie within the memory.
#[inline(always)]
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

impl staged::Frame<staged::Concrete> for RegionFrame<'_> {
    type Fact = ();
    type Control = Infallible;

    fn fact(&self, _register: Register) {}

    fn read(&mut self, _stage: &mut staged::Concrete, register: Register) -> u64 {
        self.registers.get(register).to_bits()
    }

    fn write(&mut self, _stage: &mut staged::Concrete, register: Register, value: u64, _fact: ()) {
        self.registers.set(register, Value::from_bits(value));
    }

    /// The region's activation holds no `this` of its own: a run has no `LoadThis`.
    fn this(&mut self, _stage: &mut staged::Concrete) -> u64 {
        Value::DELETED.to_bits()
    }

    fn define_this(&mut self, _stage: &mut staged::Concrete, destination: Register, this: u64) {
        self.registers.set(destination, Value::from_bits(this));
    }

    fn constant(&mut self, _stage: &mut staged::Concrete, constant: staged::Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }

    /// A run holds no truth test: its rows decide no condition from a heap value.
    fn truthiness(&mut self, _stage: &mut staged::Concrete, _register: Register) -> Option<bool> {
        None
    }

    fn branch(&mut self, _stage: &mut staged::Concrete, _condition: bool) -> Infallible {
        unreachable!("a run holds no conditional jump")
    }

    fn jump(&mut self, _stage: &mut staged::Concrete) -> Infallible {
        unreachable!("a run holds no jump")
    }

    fn boolean(&mut self, _stage: &mut staged::Concrete, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }

    fn wasm_read(
        &mut self,
        _stage: &mut staged::Concrete,
        register: Register,
        rep: staged::WasmRep,
    ) -> Option<u64> {
        let value = self.registers.get(register);
        Some(match rep {
            staged::WasmRep::Int32 => u64::from(value.as_int()? as u32),
            staged::WasmRep::Bits64 => value.bits64()?,
            staged::WasmRep::RawBits64 | staged::WasmRep::Tagged => value.to_bits(),
        })
    }

    fn wasm_write(
        &mut self,
        _stage: &mut staged::Concrete,
        register: Register,
        word: u64,
        rep: staged::WasmRep,
    ) -> Option<u64> {
        let value = match rep {
            staged::WasmRep::Int32 => self.integers.encode(word as u32 as i32),
            staged::WasmRep::Bits64 => Value::from_bits64(word)?,
            staged::WasmRep::RawBits64 | staged::WasmRep::Tagged => Value::from_bits(word),
        };
        self.registers.set(register, value);
        Some(value.to_bits())
    }

    /// The 16 bytes of the vector `register` holds in the bank, which the builder entered before
    /// the row reads it.
    fn vector(
        &mut self,
        _stage: &mut staged::Concrete,
        register: Register,
    ) -> Option<[u8; quench_runtime::wasm::V128_BYTES]> {
        // SAFETY: the builder enters every register a row reads as a vector before the row runs.
        Some(unsafe { self.bank[usize::from(register)].assume_init() }.to_le_bytes())
    }

    /// The 16 bytes of the v128 constant `constant` names.
    fn vector_constant(
        &mut self,
        _stage: &mut staged::Concrete,
        constant: staged::Constant,
    ) -> Option<[u8; quench_runtime::wasm::V128_BYTES]> {
        self.reads.v128(constant.value)
    }

    /// Define `register` with the vector `bytes` in the bank. No tagged word is made: the run
    /// reads the vector from the bank, so the word the row answers is a placeholder.
    fn set_vector(
        &mut self,
        _stage: &mut staged::Concrete,
        register: Register,
        bytes: [u8; quench_runtime::wasm::V128_BYTES],
    ) -> Option<u64> {
        self.bank[usize::from(register)].write(u128::from_le_bytes(bytes));
        Some(0)
    }

    /// The memory an admitted effective address names: the run's view, memory32 as admitted
    /// (`admit`). Its bytes are the view's bytes; the register names the same memory.
    fn wasm_memory(
        &mut self,
        _stage: &mut staged::Concrete,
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

impl staged::GlobalFrame<staged::Concrete> for RegionFrame<'_> {}

impl staged::CallFrame<staged::Concrete> for RegionFrame<'_> {}

impl staged::PropertyFrame<staged::Concrete> for RegionFrame<'_> {
    type Plans = staged::NoPlans;

    fn plans(&self) -> staged::NoPlans {
        staged::NoPlans
    }
}

impl staged::ElementFrame<staged::Concrete> for RegionFrame<'_> {}

/// The numeric operands of a run: its rows read none, since a run's numeric work is its Wasm
/// rows and its moves, which read the register file through `Frame`.
impl staged::NumericFrame<staged::Concrete> for RegionFrame<'_> {
    fn int_operand(
        &mut self,
        _stage: &mut staged::Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<staged::Int32<u64>> {
        None
    }
    fn number_operand(
        &mut self,
        _stage: &mut staged::Concrete,
        _operand: Operand,
        _miss: (),
    ) -> Option<staged::Float64<u64>> {
        None
    }
    fn prove_number(
        &mut self,
        _stage: &mut staged::Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

/// The staged row of `operation` on the run's frame: the Wasm vector, integer and access rows by
/// their own entries, every other row out of line (`staged::step_out_of_line`), so the region
/// loop does not inline the interpreter's whole row dispatch.
#[inline(always)]
fn run_row(
    stage: &mut staged::Concrete,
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
            r.set(register, vm.allocate_v128(bits.to_le_bytes()));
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
        let mut bank: Bank = [std::mem::MaybeUninit::uninit(); BANK_REGISTERS];
        // SAFETY (bank reads): the builder enters every register before a step reads it
        // from the bank, and names only registers below `BANK_REGISTERS`.
        macro_rules! get {
            ($register:expr) => {
                unsafe { bank.get_unchecked(usize::from($register)).assume_init() }
            };
        }
        macro_rules! put {
            ($register:expr, $bits:expr) => {{
                let bits: u128 = $bits;
                unsafe { bank.get_unchecked_mut(usize::from($register)).write(bits) };
            }};
        }
        // Whether this is a repeated iteration of the run's own loop (`RegionLoop`).
        let mut repeated = false;
        macro_rules! leave {
            ($leave:expr, $at:expr) => {{
                if repeated && let Some(looping) = &self.looping {
                    self.box_out(looping.carried, &bank, vm, r);
                }
                self.box_out($leave, &bank, vm, r);
                return Err($at);
            }};
        }
        let place = |bank: &Bank, place: Place| match place {
            // SAFETY: as for `get!`.
            Place::Bank(register) => unsafe {
                bank.get_unchecked(usize::from(register)).assume_init()
            },
            Place::I32(register) => u128::from(r.i32(register) as u32),
        };
        let mut stage = staged::Concrete::new(std::ptr::null());
        loop {
            for step in &self.steps {
                match *step {
                    // A repeated iteration's bank already holds every register the run unboxes,
                    // newest (`vector_regions` admits only such loops).
                    Step::Unbox { .. } if repeated => {}
                    Step::Unbox {
                        register,
                        at,
                        leave,
                    } => match vm.heap_reads().v128(r.get(register)) {
                        Some(bytes) => put!(register, u128::from_le_bytes(bytes)),
                        None => leave!(leave, at),
                    },
                    Step::Row { op, at, leave } => {
                        let outcome = {
                            let mut frame = RegionFrame {
                                bank: &mut bank,
                                registers: r,
                                reads: vm.heap_reads(),
                                memory,
                                integers,
                            };
                            run_row(&mut stage, &mut frame, self.rows[op as usize])
                        };
                        match outcome {
                            staged::Step::Value(_) => {}
                            staged::Step::Unresolved => leave!(leave, at),
                            staged::Step::Control(never) => match never {},
                        }
                    }
                    Step::Lanes {
                        kernel,
                        lane,
                        a,
                        b,
                        c,
                    } => {
                        let left = place(&bank, b);
                        let right = c.map_or(0, |c| place(&bank, c));
                        r.set(
                            a,
                            integers.encode(kernel.apply_bits(left, right, lane) as u32 as i32),
                        );
                    }
                    Step::VectorMove { a, b } => put!(a, get!(b)),
                    Step::Constant { a, value } => r.set(a, value),
                    Step::VectorConstant { a, bits } => put!(a, bits),
                    Step::Load {
                        a,
                        address,
                        at,
                        leave,
                    } => {
                        match r
                            .get(address)
                            .bits64()
                            .and_then(|address| vector_bytes(memory, address))
                        {
                            // SAFETY: `vector_bytes` keeps the vector's bytes in the memory.
                            Some(bytes) => put!(a, u128::from_le_bytes(unsafe { bytes.read() })),
                            None => leave!(leave, at),
                        }
                    }
                    Step::Store {
                        value,
                        address,
                        at,
                        leave,
                    } => {
                        match r
                            .get(address)
                            .bits64()
                            .and_then(|address| vector_bytes(memory, address))
                        {
                            Some(bytes) => {
                                let bits = get!(value);
                                // SAFETY: as for `Step::Load`.
                                unsafe { bytes.write(bits.to_le_bytes()) }
                            }
                            None => leave!(leave, at),
                        }
                    }
                }
            }
            // The run's own back edge, unless a safepoint is due there: then, as when the loop
            // exits, the closing jump's record runs after the run.
            let Some(looping) = self.looping.filter(|_| may_loop) else {
                break;
            };
            let right = match looping.right {
                I32Right::Register(register) => r.i32(register),
                I32Right::Immediate(value) => value,
            };
            if looping.comparison.evaluate(r.i32(looping.left), right) != Ok(1) || below_floor() {
                break;
            }
            repeated = true;
        }
        if self.end.start != self.end.end {
            self.box_out(self.end, &bank, vm, r);
        }
        Ok(())
    }
}

lane_handler! {
    /// A vector region (`VectorRegion`): its run of records as one, continuing after them,
    /// or at the record the general path executes.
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
            // SAFETY: `at` is a record of the run.
            return exit(unsafe { ip.add(at as usize) });
        }
        let acc = if region.acc == NO_ACCUMULATOR { view.acc } else { Slot::of(r.get(region.acc)) };
        // SAFETY: a run ends before its function's terminator.
        next!(cx, r, unsafe { ip.add(region.records) }, Carried { acc, ..view })
    }
}

/// The handler of a region's first record.
pub(crate) fn region_handler() -> Handler {
    vector_region_row
}

/// What an admitted instruction is to a run: the admission decision, with the record's staged
/// operation decoded once (`decode_row`) where a row computes it.

#[path = "vector_region/plan.rs"]
mod plan;
#[cfg(feature = "jit")]
pub(crate) use plan::vector_regions;

#[cfg(test)]
#[path = "vector_region/tests.rs"]
mod tests;
