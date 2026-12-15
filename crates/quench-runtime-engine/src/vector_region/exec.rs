//! A run's execution: each step's effects on the bank of unboxed vectors, the register file and
//! the memory, and the exit that boxes the bank back into registers (`VectorRegion::box_out`).

use super::*;
use quench_runtime::value::IntegerEncoding;
use quench_runtime::vm::engine_types::{Place, Step};

/// One run's execution: the region it runs, the lane state its records read and write, the
/// bank of unboxed vectors, and the staged state its rows run on.
pub(super) struct Exec<'a> {
    region: &'a VectorRegion,
    vm: &'a mut Vm,
    r: Registers,
    memory: MemoryView,
    integers: IntegerEncoding,
    bank: Bank,
    /// Whether this is a repeated iteration of the run's own loop (`RegionLoop`).
    repeated: bool,
}

impl<'a> Exec<'a> {
    pub(super) fn new(
        region: &'a VectorRegion,
        vm: &'a mut Vm,
        r: Registers,
        memory: MemoryView,
        integers: IntegerEncoding,
    ) -> Self {
        Self {
            region,
            vm,
            r,
            memory,
            integers,
            bank: [std::mem::MaybeUninit::uninit(); BANK_REGISTERS],
            repeated: false,
        }
    }

    /// Begins a repeated iteration of the run's loop.
    pub(super) fn repeat(&mut self) {
        self.repeated = true;
    }

    /// Ends the run: boxes the registers its end leaves live, when it leaves any.
    pub(super) fn finish(self, end: Leave) {
        if end.start != end.end {
            self.region.box_out(end, &self.bank, self.vm, self.r);
        }
    }

    /// Runs one step; `Err(at)` names the record the general path executes.
    pub(super) fn step(&mut self, step: &Step) -> Result<(), u32> {
        match *step {
            Step::Unbox { .. } if self.repeated => Ok(()),
            Step::Unbox {
                register,
                at,
                leave,
            } => self.unbox(register, at, leave),
            Step::Row { op, at, leave } => self.row(op, at, leave),
            Step::Load {
                a,
                address,
                at,
                leave,
            } => self.load(a, address, at, leave),
            Step::Store {
                value,
                address,
                at,
                leave,
            } => self.store(value, address, at, leave),
            _ => {
                self.compute(*step);
                Ok(())
            }
        }
    }

    /// A lane operator, a register move or a constant: its result goes to the register file or
    /// the bank.
    fn compute(&mut self, step: Step) {
        match step {
            Step::Lanes {
                kernel,
                lane,
                a,
                b,
                c,
            } => {
                let left = self.place(b);
                let right = c.map_or(0, |c| self.place(c));
                let bits = kernel.apply_bits(left, right, lane);
                self.r.set(Register::from_raw(a), self.integers.encode(bits as u32 as i32));
            }
            Step::VectorMove { a, b } => {
                let bits = self.read_bank(b);
                self.write_bank(a, bits);
            }
            Step::Constant { a, value } => self.r.set(Register::from_raw(a), value),
            Step::VectorConstant { a, bits } => self.write_bank(a, bits),
            _ => unreachable!("a compute step is a lane operator, a move or a constant"),
        }
    }

    /// The bits of a lane operand: a bank vector, or an i32 register widened.
    fn place(&self, place: Place) -> u128 {
        match place {
            Place::Bank(register) => self.read_bank(register),
            Place::I32(register) => u128::from(self.r.i32(Register::from_raw(register)) as u32),
        }
    }

    fn read_bank(&self, register: u16) -> u128 {
        // SAFETY: the builder enters every register before a step reads it from the bank, and
        // names only registers below `BANK_REGISTERS`.
        unsafe { self.bank.get_unchecked(usize::from(register)).assume_init() }
    }

    fn write_bank(&mut self, register: u16, bits: u128) {
        // SAFETY: as for `read_bank`.
        unsafe {
            self.bank
                .get_unchecked_mut(usize::from(register))
                .write(bits)
        };
    }

    /// A register's vector enters the bank, or the run leaves where its heap cell is no vector.
    fn unbox(&mut self, register: Register, at: u32, leave: Leave) -> Result<(), u32> {
        let bytes = self.vm.heap_reads().v128(self.r.get(register));
        match bytes {
            Some(bytes) => {
                self.write_bank(register.raw(), u128::from_le_bytes(bytes));
                Ok(())
            }
            None => self.leave(leave, at),
        }
    }

    /// The staged row of the record `op` computes on the run's frame; the run leaves where no
    /// row answers.
    fn row(&mut self, op: u32, at: u32, leave: Leave) -> Result<(), u32> {
        // A read stage of the heap as it stands for this row: a row may grow an arena between rows.
        let mut stage = self.vm.heap_reads().reading_stage();
        let outcome = {
            let mut frame = RegionFrame {
                bank: &mut self.bank,
                registers: self.r,
                reads: self.vm.heap_reads(),
                memory: self.memory,
                integers: self.integers,
            };
            run_row(&mut stage, &mut frame, self.region.rows[op as usize])
        };
        match outcome {
            staged::Step::Value(_) => Ok(()),
            staged::Step::Unresolved => self.leave(leave, at),
            staged::Step::Control(never) => match never {},
        }
    }

    /// The vector at the admitted address enters the bank, or the run leaves for the record.
    fn load(&mut self, a: u16, address: u16, at: u32, leave: Leave) -> Result<(), u32> {
        let bytes = self.admitted_vector(address);
        match bytes {
            // SAFETY: `vector_bytes` keeps the vector's bytes in the memory.
            Some(bytes) => {
                self.write_bank(a, u128::from_le_bytes(unsafe { bytes.read() }));
                Ok(())
            }
            None => self.leave(leave, at),
        }
    }

    /// The bank's vector is written to the admitted address, or the run leaves for the record.
    fn store(&mut self, value: u16, address: u16, at: u32, leave: Leave) -> Result<(), u32> {
        let bytes = self.admitted_vector(address);
        match bytes {
            Some(bytes) => {
                let bits = self.read_bank(value);
                // SAFETY: as for `load`.
                unsafe { bytes.write(bits.to_le_bytes()) };
                Ok(())
            }
            None => self.leave(leave, at),
        }
    }

    /// The vector at the address register `address` holds, when its bytes lie in the memory.
    fn admitted_vector(&self, address: u16) -> Option<*mut [u8; quench_runtime::wasm::V128_BYTES]> {
        self.r
            .get(Register::from_raw(address))
            .bits64()
            .and_then(|address| vector_bytes(self.memory, address))
    }

    /// Leaves the run at `at`, boxing the registers `leave` names and, in a repeated iteration,
    /// the loop's carried ones.
    fn leave(&mut self, leave: Leave, at: u32) -> Result<(), u32> {
        if self.repeated
            && let Some(looping) = &self.region.looping
        {
            self.region
                .box_out(looping.carried, &self.bank, self.vm, self.r);
        }
        self.region.box_out(leave, &self.bank, self.vm, self.r);
        Err(at)
    }
}
