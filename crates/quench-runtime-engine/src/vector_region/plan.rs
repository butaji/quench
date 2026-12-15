//! Planning vector regions: which instructions a region admits, and how its steps are built.

use super::*;
use quench_runtime::bitset::BitSet;
use quench_runtime::compile::liveness::{RegisterMasks, register_in};
use quench_runtime::vm::engine_types::RegionLoop;
use quench_runtime::wasm::simd::SimdKernel;

#[path = "plan/lanes.rs"]
mod lanes;

#[derive(Clone, Copy)]
enum VectorAdmission {
    /// A SIMD operator: its row where it yields a vector; the kernel plans the bank and the
    /// operands, and an i32 result is computed by `Step::Lanes`.
    Simd {
        kernel: &'static SimdKernel,
        lane: u8,
        row: Row,
    },
    Shuffle {
        row: Row,
    },
    Move {
        row: Row,
    },
    Constant(Value),
    VectorConstant(u128),
    I32 {
        operator: I32BinaryOperator,
        immediate: Option<i32>,
        row: Row,
    },
    Address {
        row: Row,
    },
    Load,
    Store,
}

#[path = "plan/admission.rs"]
mod admission;
use admission::*;

/// A run under construction: the registers its bank holds after the steps so far, the
/// constants registers hold, and those whose slots still lack their constant (`pending`).
struct Builder<'a> {
    live: &'a RegisterMasks,
    start: usize,
    steps: Vec<Step>,
    rows: Vec<Row>,
    spills: Vec<u16>,
    bank: RegisterSet,
    constants: [Option<Value>; BANK_REGISTERS],
    pending: RegisterSet,
    vectors: usize,
    last_leave: Option<Leave>,
    /// Registers the run unboxes, and registers it writes as scalars.
    unboxed: RegisterSet,
    scalar_written: RegisterSet,
}

impl Builder<'_> {
    fn at(&self, pc: usize) -> u32 {
        (pc - self.start) as u32
    }

    /// Write the pending constants of `registers` to their slots.
    fn settle(&mut self, registers: RegisterSet) {
        let settled = self.pending & registers;
        for register in (0..BANK_REGISTERS as u16)
            .filter(|&register| register_in(settled, usize::from(register)))
        {
            let value =
                self.constants[usize::from(register)].expect("a pending register holds a constant");
            self.steps.push(Step::Constant { a: register, value });
        }
        self.pending &= !settled;
    }

    /// Before the instruction at `pc`, where the general path may execute it: settle the
    /// constants liveness reads, and name the bank's registers it reads, which leaving
    /// boxes. Leaving points with the same set share its range.
    fn leave(&mut self, pc: usize) -> Leave {
        let live = self.live.get(pc).unwrap_or(RegisterSet::MAX);
        self.settle(live);
        let boxed = self.bank & live;
        let registers = (0..BANK_REGISTERS as u16)
            .filter(|&register| register_in(boxed, usize::from(register)));
        if let Some(last) = self.last_leave
            && self.spills[last.start as usize..last.end as usize]
                .iter()
                .copied()
                .eq(registers.clone())
        {
            return last;
        }
        let start = self.spills.len() as u32;
        self.spills.extend(registers);
        let leave = Leave {
            start,
            end: self.spills.len() as u32,
        };
        self.last_leave = Some(leave);
        leave
    }

    /// The loop `jump`, the instruction after the run, closes when it jumps back to the run's
    /// first record `start` on an i32 comparison of registers outside the bank, and every
    /// register the run unboxes ends the run in the bank, never written as a scalar: a
    /// repeated iteration then finds each newest in the bank. Settles every pending constant,
    /// so a repeated iteration's slot reads see what the previous one loaded.
    fn closing_loop(&mut self, jump: WideInstruction, start: usize) -> Option<RegionLoop> {
        let (comparison, right) = loop_comparison(jump)?;
        let left = jump.a();
        let in_bank = |register: Register| {
            usize::from(register) < BANK_REGISTERS && register_in(self.bank, usize::from(register))
        };
        let right_in_bank = matches!(right, I32Right::Register(register) if in_bank(register));
        if jump.jump_target() as usize != start
            || in_bank(Register::from_raw(left))
            || right_in_bank
            || self.unboxed & !self.bank != RegisterSet::default()
            || self.unboxed & self.scalar_written != RegisterSet::default()
        {
            return None;
        }
        self.settle(self.pending);
        let start = self.spills.len() as u32;
        let bank = self.bank;
        self.spills.extend(
            (0..BANK_REGISTERS as u16).filter(|&register| register_in(bank, usize::from(register))),
        );
        let carried = Leave {
            start,
            end: self.spills.len() as u32,
        };
        self.last_leave = None;
        Some(RegionLoop {
            comparison,
            left,
            right,
            carried,
        })
    }

    /// Read `register` as a vector: enter it into the bank first.
    fn vector(&mut self, pc: usize, register: u16) {
        if !register_in(self.bank, usize::from(register)) {
            let leave = self.leave(pc);
            self.steps.push(Step::Unbox {
                register: Register::from_raw(register),
                at: self.at(pc),
                leave,
            });
            self.bank |= RegisterSet::bit(usize::from(register));
            self.unboxed |= RegisterSet::bit(usize::from(register));
        }
    }

    /// Read `register`'s slot as a scalar: settle its constant first.
    fn scalar(&mut self, register: u16) {
        self.settle(RegisterSet::bit(usize::from(register)));
    }

    fn write(&mut self, register: u16, vector: bool, constant: Option<Value>) {
        let bit = RegisterSet::bit(usize::from(register));
        self.pending &= !bit;
        if vector {
            self.bank |= bit;
            self.vectors += 1;
        } else {
            self.bank &= !bit;
            self.scalar_written |= bit;
        }
        self.constants[usize::from(register)] = constant;
    }

    fn in_bank(&self, register: u16) -> bool {
        register_in(self.bank, usize::from(register))
    }

    /// Add the staged row `row` of the record at `pc`, which leaves with `leave` boxed.
    fn row(&mut self, pc: usize, row: Row, leave: Leave) {
        self.rows.push(row);
        self.steps.push(Step::Row {
            op: self.rows.len() as u32 - 1,
            at: self.at(pc),
            leave,
        });
    }

    /// Whether the registers `a`, `b` and `c` lie in the bank and `admitted` reads no boxed scalar.
    fn admits(&self, admitted: VectorAdmission, a: u16, b: u16, c: u16) -> bool {
        let in_bank = [a, b, c]
            .into_iter()
            .all(|register| usize::from(register) < BANK_REGISTERS);
        in_bank && !self.reads_boxed_scalar(admitted, b, c)
    }

    /// Add the shuffle at `pc`, which reads the vectors `b` and `c` and writes `a`.
    fn add_shuffle(&mut self, pc: usize, a: u16, b: u16, c: u16, row: Row) {
        self.vector(pc, b);
        self.vector(pc, c);
        let leave = self.leave(pc);
        self.row(pc, row, leave);
        self.write(a, true, None);
    }

    /// Add the address computation at `pc`, which reads the scalar `b` and writes `a`.
    fn add_address(&mut self, pc: usize, b: u16, a: u16, row: Row) {
        self.scalar(b);
        let leave = self.leave(pc);
        self.row(pc, row, leave);
        self.write(a, false, None);
    }

    /// Add the load at `pc`, which reads the scalar address `c` and writes the vector `a`.
    fn add_load(&mut self, pc: usize, a: u16, c: u16) {
        self.scalar(c);
        let leave = self.leave(pc);
        self.steps.push(Step::Load {
            a,
            address: c,
            at: self.at(pc),
            leave,
        });
        self.write(a, true, None);
    }

    /// Add the store at `pc`, which writes the vector `a` to the scalar address `c`.
    fn add_store(&mut self, pc: usize, a: u16, c: u16) {
        self.scalar(c);
        self.vector(pc, a);
        let leave = self.leave(pc);
        self.steps.push(Step::Store {
            value: a,
            address: c,
            at: self.at(pc),
            leave,
        });
    }

    /// Whether `admitted` reads a scalar register of `b` or `c` that the bank holds, which would
    /// need it boxed mid-run.
    fn reads_boxed_scalar(&self, admitted: VectorAdmission, b: u16, c: u16) -> bool {
        // A scalar read of a register the bank holds would need it boxed mid-run.
        let scalar_reads: &[u16] = match admitted {
            VectorAdmission::Simd { kernel, .. } => {
                match (is_vector(kernel.left), kernel.right.map(is_vector)) {
                    (false, Some(false)) => &[b, c],
                    (false, _) => &[b],
                    (true, Some(false)) => &[c],
                    (true, _) => &[],
                }
            }
            VectorAdmission::I32 {
                immediate: None, ..
            } => &[b, c],
            VectorAdmission::I32 {
                immediate: Some(_), ..
            }
            | VectorAdmission::Address { .. } => &[b],
            VectorAdmission::Load | VectorAdmission::Store => &[c],
            _ => &[],
        };
        scalar_reads.iter().any(|&register| self.in_bank(register))
    }

    /// A SIMD operator: a vector result is a row in the bank, else a lane step reads its operands.
    fn add_simd(
        &mut self,
        pc: usize,
        a: u16,
        b: u16,
        c: u16,
        kernel: &'static SimdKernel,
        lane: u8,
        row: Row,
    ) {
        let result = kernel.result_type(lane);
        for (register, ty) in [(b, Some(kernel.left)), (c, kernel.right)] {
            match ty {
                Some(ty) if is_vector(ty) => self.vector(pc, register),
                Some(_) => self.scalar(register),
                None => {}
            }
        }
        if is_vector(result) {
            let leave = self.leave(pc);
            self.row(pc, row, leave);
        } else {
            self.push_lanes_step(a, b, c, kernel, lane);
        }
        self.write(a, is_vector(result), None);
    }

    /// The lane step of a SIMD operator with a scalar result: its operands are read from the bank or the file.
    fn push_lanes_step(&mut self, a: u16, b: u16, c: u16, kernel: &'static SimdKernel, lane: u8) {
        let place = |register, ty| {
            if is_vector(ty) {
                Place::Bank(register)
            } else {
                Place::I32(register)
            }
        };
        let c = kernel.right.map(|ty| place(c, ty));
        self.steps.push(Step::Lanes {
            kernel,
            lane,
            a,
            b: place(b, kernel.left),
            c,
        });
    }

    /// A copy: a bank register copies as a vector move, a pending constant as the constant, and
    /// anything else through its row.
    fn add_move(&mut self, pc: usize, a: u16, b: u16, row: Row) {
        let constant = self.constants[usize::from(b)];
        if self.in_bank(b) {
            self.steps.push(Step::VectorMove { a, b });
            self.write(a, true, None);
            self.vectors -= 1;
        } else if register_in(self.pending, usize::from(b)) {
            // The copy is the constant, pending as its source is.
            self.write(a, false, constant);
            self.pending |= RegisterSet::bit(usize::from(a));
        } else {
            let leave = self.leave(pc);
            self.row(pc, row, leave);
            self.write(a, false, constant);
        }
    }

    /// An i32 operator: its operands are scalars, and only a division can leave the run.
    fn add_i32(
        &mut self,
        pc: usize,
        a: u16,
        b: u16,
        c: u16,
        operator: I32BinaryOperator,
        immediate: Option<i32>,
        row: Row,
    ) {
        self.scalar(b);
        if immediate.is_none() {
            self.scalar(c);
        }
        // Only a division can trap, which its operator shows dividing by zero; any
        // other operator never leaves, so its row needs no registers boxed.
        let leave = if operator.evaluate(1, 0).is_err() {
            self.leave(pc)
        } else {
            Leave { start: 0, end: 0 }
        };
        self.row(pc, row, leave);
        self.write(a, false, None);
    }
}

/// Whether `ty` is a vector type.
fn is_vector(ty: quench_runtime::WasmType) -> bool {
    ty == quench_runtime::WasmType::V128
}

/// The end of the run that starts at `pc`: the records from `pc` on that the builder takes, up to
/// the first jump target after `pc`, the first exit, or the first record that is not admitted.
fn admitted_run_end(
    builder: &mut Builder<'_>,
    decoded: &[WideInstruction],
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    memory_register: Option<u16>,
    jump_targets: &InstructionSet,
    exits: &BitSet,
    pc: usize,
) -> usize {
    let mut end = pc;
    while end < decoded.len()
        && (end == pc || !jump_targets.contains(end))
        && !exits.contains(end)
        && let Some(admitted) = admit(decoded[end], constants, heap, memory_register)
        && builder.add(end, decoded[end], admitted).is_some()
    {
        end += 1;
    }
    end
}

/// The region a builder that admitted `pc..end` makes, with its loop and leave.
fn region_of(
    mut builder: Builder<'_>,
    decoded: &[WideInstruction],
    pc: usize,
    end: usize,
    produced: &[Option<u16>],
) -> VectorRegion {
    let looping = decoded
        .get(end)
        .and_then(|&jump| builder.closing_loop(jump, pc));
    let leave = builder.leave(end);
    let acc = produced[end - 1].unwrap_or(NO_ACCUMULATOR);
    VectorRegion {
        first: pc,
        steps: builder.steps.into_boxed_slice(),
        rows: builder.rows.into_boxed_slice(),
        spills: builder.spills.into_boxed_slice(),
        records: end - pc,
        end: leave,
        acc,
        looping,
    }
}

impl<'a> Builder<'a> {
    /// The builder of a run that starts at `start`, with nothing admitted yet.
    fn new(live: &'a RegisterMasks, start: usize) -> Self {
        Self {
            live,
            start,
            steps: Vec::new(),
            rows: Vec::new(),
            spills: Vec::new(),
            bank: RegisterSet::default(),
            constants: [None; BANK_REGISTERS],
            pending: RegisterSet::default(),
            vectors: 0,
            last_leave: None,
            unboxed: RegisterSet::default(),
            scalar_written: RegisterSet::default(),
        }
    }
}

/// The vector regions of a Wasm function's records, by their first record: each maximal
/// run of admitted instructions that a jump enters only at its start and that computes at
/// least `REGION_MIN_VECTORS` vectors. A run holds no record the general path executes
/// (`exits`); `produced` is each record's carried accumulator register, as the view
/// selected it.
pub(crate) fn vector_regions(
    decoded: &[WideInstruction],
    constants: &[Value],
    heap: quench_runtime::vm::tier_queries::HeapReads<'_>,
    memory_register: Option<u16>,
    live: &RegisterMasks,
    jump_targets: &InstructionSet,
    exits: &BitSet,
    produced: &[Option<u16>],
) -> Vec<VectorRegion> {
    let mut regions = Vec::new();
    let mut pc = 0;
    while pc < decoded.len() {
        let mut builder = Builder::new(live, pc);
        let end = admitted_run_end(
            &mut builder,
            decoded,
            constants,
            heap,
            memory_register,
            jump_targets,
            exits,
            pc,
        );
        if builder.vectors >= REGION_MIN_VECTORS {
            regions.push(region_of(builder, decoded, pc, end, produced));
        }
        pc = end.max(pc + 1);
    }
    regions
}
