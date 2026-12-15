//! The b-jit's Wasm functions: each bytecode instruction becomes the stencil row of the staged
//! rule it runs (`quench-bjit/stencils/wasm_rows.rs`), copied and patched into one function
//! behind the entry routine (`wasm_entry.rs`), with the u-jit's `WasmEntry` ABI, so the driver
//! places a stitched function where it would place a compiled one. The instructions decode
//! through the tables every tier reads (`Step`, `WasmOperation`); nothing here names an opcode.
//!
//! A function's frame is the native stack words the entry reserves: the result pointer, then one
//! machine word per register (a 32-bit value zero-extended), so a register's hole is its byte
//! offset `8 * (1 + register)`. A row that traps leaves through the trap routine, which returns
//! the status the row left; a return copies its register through the result pointer.

use super::CONTEXT_MEMORY_LENGTH;
use super::stitcher::{self, Behind};
use super::wasm_gc_walk::gc;
use super::wasm_memory_walk::memory;
use super::wasm_numeric_walk::{NumericSink, numeric};
use super::wasm_table_walk;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use quench_bjit::wasm::{self as codes, WasmCode};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_runtime::bytecode::{Function, Register, WideInstruction};
use quench_runtime::staged::frame::WASM_HEADER_WORDS;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_operation::WasmOperation;
use quench_runtime::staged::wasm_float::Float;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_instance::Instance;
use quench_runtime::staged::wasm_memory::{Access, Memory};
use quench_runtime::staged::wasm_operation::{Form, Operand};
use quench_runtime::staged::wasm_step::Step;
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary};
use quench_runtime::wasm::integer::{I64BinaryOperator as Binary, I64UnaryOperator as Unary};
/// The high half of a 64-bit word, a 32-bit value packed above its low half.
pub const HIGH_HALF_SHIFT: u32 = 32;
/// The bit at which a request stores its immediate.
pub const REQUEST_IMM_SHIFT: u32 = 8;
/// The bit at which a table request stores its second immediate.
pub const REQUEST_SECOND_SHIFT: u32 = 24;
/// A branch-table run of at most this many cases is tested one case at a time.
const LINEAR_SEARCH_CASES: usize = 4;
/// The split of a case range at each binary-search step.
const BINARY_SEARCH_SPLIT: usize = 2;
/// The fourth hole of a row, past its three register holes: a call's length, a select's condition,
/// a memory operation's length.
pub const EXTRA_HOLE: usize = 3;
/// The holes a plain row zeroes.
const ZEROED_ROW_HOLES: usize = 3;
/// The alignment of a Wasm frame, in bytes.
pub const FRAME_ALIGN: u64 = 16;
/// The bytes a pushed return address takes.
pub const RETURN_ADDRESS_BYTES: u64 = 8;
/// The vector words each register's entry zeroing covers.
const VECTOR_WORDS_PER_REGISTER: u64 = 2;

/// The frame word a register is, past the header words.
const fn slot(register: Register) -> u64 {
    quench_bjit::call_record::REGISTER_BYTES as u64 * (WASM_HEADER_WORDS as u64 + register.raw() as u64)
}

/// The word an integer constant is at `width`: an i32 zero-extended.
const fn word(width: Width, value: i64) -> u64 {
    match width {
        Width::I32 => value as u32 as u64,
        Width::I64 => value as u64,
    }
}

const fn float_code(float: quench_runtime::staged::wasm_float::Float) -> u8 {
    match float {
        quench_runtime::staged::wasm_float::Float::F32 => codes::W32,
        quench_runtime::staged::wasm_float::Float::F64 => codes::W64,
    }
}

const fn width_code(width: Width) -> u8 {
    match width {
        Width::I32 => codes::W32,
        Width::I64 => codes::W64,
    }
}
#[path = "wasm_stitch/plan.rs"]
pub mod plan;
use plan::*;

/// The b-jit as a Wasm tier (`staged::wasm_step::WasmTier`): each family plans its stencil
/// rows over frame slots, `None` where it has none yet (the function stays interpreted).
struct Rows<'r, 'w> {
    instructions: &'r [WideInstruction],
    returns: bool,
    world: &'r World<'w>,
}

impl quench_runtime::staged::wasm_step::WasmTier for Rows<'_, '_> {
    type Out = Option<Vec<Planned>>;

    fn numeric(
        &mut self,
        _pc: usize,
        instruction: WideInstruction,
        operation: quench_runtime::staged::wasm_operation::WasmOperation,
    ) -> Self::Out {
        Some(numeric(self, instruction, operation))
    }

    fn instance(&mut self, pc: usize, instruction: WideInstruction, step: Instance) -> Self::Out {
        let world = self.world;
        let (a, b) = (instruction.register_a(), instruction.register_b());
        if let Some(rows) = wasm_stitch_simd::instance(pc, instruction, step, world) {
            return Some(rows);
        }
        if let Some(registers) = step.constant_registers(instruction) {
            let value = (world.constant)(instruction.constant_index())?;
            return Some(
                registers
                    .registers().map(|register| {
                        row(
                            (codes::CONSTANT, 0, codes::W64, codes::IMMEDIATE),
                            [slot(register), 0, value],
                            None,
                        )
                    })
                    .collect(),
            );
        }
        match step {
            Instance::Move => Some(vec![row(
                (codes::MOVE, 0, codes::W64, codes::REGISTER),
                [slot(a), slot(b), 0],
                None,
            )]),
            Instance::Binding if world.memory_slot == Some(instruction.imm()) => Some(vec![]),
            // Any other binding register is read only by global and table rows (the u-jit's
            // plan admits no other reader of a binding), which read the context; it places nothing.
            Instance::Binding => Some(vec![]),
            Instance::GlobalGet | Instance::GlobalSet => {
                wasm_stitch_global::global(pc, instruction, step, world)
            }
            _ => None,
        }
    }

    fn memory(&mut self, pc: usize, instruction: WideInstruction, step: Memory) -> Self::Out {
        memory(self, instruction, step).or_else(|| instance_op(pc, instruction, step, self.world))
    }

    fn flow(&mut self, pc: usize, instruction: WideInstruction, flow: Flow) -> Self::Out {
        let (a, b) = (instruction.register_a(), instruction.register_b());
        match flow {
            Flow::Jump => Some(vec![row(
                (codes::GOTO, 0, codes::W64, codes::REGISTER),
                [0; ZEROED_ROW_HOLES],
                Some(instruction.jump_target() as usize),
            )]),
            Flow::Select => {
                let (condition, _) = instruction.register_pair();
                let mut select = row(
                    (codes::SELECT, 0, codes::W64, codes::REGISTER),
                    [slot(a), slot(b), slot(instruction.register_c())],
                    None,
                );
                select.holes[EXTRA_HOLE] = slot(condition);
                Some(vec![select])
            }
            Flow::Unreachable => Some(vec![row(
                (codes::TRAP, 0, codes::W64, codes::REGISTER),
                [0; ZEROED_ROW_HOLES],
                None,
            )]),
            Flow::Table => self.branch_table(pc, instruction),
            Flow::Return => Some(vec![self.return_row(instruction)]),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    fn call(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        call: quench_runtime::staged::wasm_call::Call,
    ) -> Self::Out {
        let world = self.world;
        match call {
            quench_runtime::staged::wasm_call::Call::Known => self.known_row(pc, instruction),
            quench_runtime::staged::wasm_call::Call::IndirectTarget => {
                indirect::target(pc, self.instructions)
            }
            quench_runtime::staged::wasm_call::Call::Reference => {
                if !world.memory_stable {
                    return None;
                }
                let mut rows = indirect::reference(pc, self.instructions, world)?;
                // A flagged call returns its result: nothing follows it on this path.
                if instruction.returns_from_frame() {
                    rows.push(wasm_stitch_tail::leave(instruction, self.returns));
                }
                Some(rows)
            }
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }

    fn table(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: quench_runtime::staged::wasm_table_ops::TableOp,
    ) -> Self::Out {
        wasm_table_walk::table(self, pc, instruction, op)
    }

    fn simd(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        step: quench_runtime::staged::wasm_simd::Simd,
    ) -> Self::Out {
        wasm_stitch_simd::simd(instruction, step, self.world)
            .or_else(|| wasm_stitch_simd_more::simd_more(pc, instruction, self.world))
    }

    fn gc(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: quench_runtime::staged::wasm_gc::GcOp,
    ) -> Self::Out {
        // The callouts run no Wasm code, but a row that calls a VM callout shares the memory gate
        // of the others: the memory base must not move during one.
        if !self.world.memory_stable {
            return None;
        }
        gc(self, pc, instruction, op)
    }

    /// The b-jit has no rows for exception operations yet: such a function stays interpreted.
    fn exception(
        &mut self,
        _pc: usize,
        _instruction: WideInstruction,
        _op: quench_runtime::staged::wasm_exception::Exception,
    ) -> Self::Out {
        None
    }

    /// The b-jit has no rows for atomic operations: such a function stays interpreted.
    fn atomic(
        &mut self,
        _pc: usize,
        _instruction: WideInstruction,
        _op: quench_runtime::staged::wasm_atomic::Atomic,
    ) -> Self::Out {
        None
    }
}

impl Rows<'_, '_> {
    /// The row of a known call: a tail call calls, then leaves, as the u-jit's does; any other calls its callee.
    fn known_row(&self, pc: usize, instruction: WideInstruction) -> Option<Vec<Planned>> {
        let (world, a) = (self.world, instruction.register_a());
        if quench_runtime::vm::engine_types::returns_from_frame_bits(a.raw()) {
            return wasm_stitch_tail::tail(pc, instruction, self.returns, world);
        }
        let window = quench_runtime::bytecode::ImmediateLayout::call_window_base(instruction.imm());
        Some(vec![known_call(
            a,
            window,
            (
                usize::from(instruction.known_function_index()),
                instruction.call_window().count,
            ),
            world,
        )?])
    }

    /// The rows of a branch table: its index register selects one case, else the default.
    fn branch_table(&self, pc: usize, instruction: WideInstruction) -> Option<Vec<Planned>> {
        let entries = quench_runtime::bytecode::branch_table_entries(pc, instruction);
        let targets: Vec<usize> = entries
            .map(|entry| {
                self.instructions
                    .get(entry)
                    .map(|jump| jump.jump_target() as usize)
            })
            .collect::<Option<_>>()?;
        let (default, cases) = targets.split_last()?;
        Some(table(instruction.register_a(), cases, *default))
    }

    /// The row a return leaves by: it returns its register's word, or nothing in a void function.
    fn return_row(&self, instruction: WideInstruction) -> Planned {
        if self.returns {
            Planned {
                stencil: "leave_wasm_word",
                holes: padded_holes([slot(instruction.register_a())]),
                taken: None,
            }
        } else {
            Planned {
                stencil: "leave_wasm_void",
                holes: padded_holes([]),
                taken: None,
            }
        }
    }
}

/// The frame's bytes: the result pointer and the registers, 8 more than a multiple of 16 so the
/// entry's call of the first row is aligned (`wasm_entry.rs`).
const fn frame_bytes(registers: u16) -> u64 {
    padded_frame(slot(Register::from_raw(registers)))
}

/// The frame's bytes for a frame of `bytes` bytes before padding: the padding of `frame_bytes`,
/// shared with the vector area's frame (`wasm_stitch_simd::frame_bytes`).
#[cfg(target_arch = "x86_64")]
const fn padded_frame(bytes: u64) -> u64 {
    if bytes % FRAME_ALIGN == RETURN_ADDRESS_BYTES {
        bytes
    } else {
        bytes + RETURN_ADDRESS_BYTES
    }
}

/// The frame's bytes on AArch64 (`wasm_entry_a64.rs`): `sp` must stay 16-byte aligned, and there is no
/// pushed return address, so the frame is a multiple of 16.
#[cfg(not(target_arch = "x86_64"))]
const fn padded_frame(bytes: u64) -> u64 {
    (bytes + FRAME_ALIGN - 1) & !(FRAME_ALIGN - 1)
}

/// The entry for `params` arguments and `rest` zeroed registers: the variant of its parameter
/// count (`wasm_entry.rs`, unzeroed when `rest` is 0), else the generic entry. A target without
/// the variants (AArch64) has the generic entry alone.
fn entry_stencil(params: usize, rest: u64) -> Option<Stencil> {
    let variants = if rest == 0 {
        &ENTRY_UNZEROED
    } else {
        &ENTRY_ZEROED
    };
    variants
        .get(params)
        .and_then(|name| stitcher::library(name))
        .or_else(|| stitcher::library("entry_wasm"))
}

/// The x86-64 entry variants by parameter count, zeroing the registers after the arguments.
const ENTRY_ZEROED: [&str; 5] = [
    "entry_wasm_p0",
    "entry_wasm_p1",
    "entry_wasm_p2",
    "entry_wasm_p3",
    "entry_wasm_p4",
];
/// The same, for an entry with no registers after its arguments.
const ENTRY_UNZEROED: [&str; 5] = [
    "entry_wasm_p0_nz",
    "entry_wasm_p1_nz",
    "entry_wasm_p2_nz",
    "entry_wasm_p3_nz",
    "entry_wasm_p4_nz",
];

pub use quench_runtime::vm::engine_types::World;

pub use quench_runtime::vm::engine_types::IndirectSite;
#[path = "wasm_stitch/assembly.rs"]
pub mod assembly;
pub use assembly::{stitch, stitch_naming};

#[path = "wasm_stitch_memory.rs"]
pub mod wasm_stitch_memory;
#[path = "wasm_stitch_gc.rs"]
pub mod wasm_stitch_gc;
#[path = "wasm_stitch_global.rs"]
pub mod wasm_stitch_global;
#[path = "wasm_stitch_instance.rs"]
pub mod wasm_stitch_instance;
#[path = "wasm_stitch_roots.rs"]
pub mod wasm_stitch_roots;
#[path = "wasm_stitch_simd.rs"]
pub mod wasm_stitch_simd;
#[path = "wasm_stitch_simd_more.rs"]
pub mod wasm_stitch_simd_more;
#[path = "wasm_stitch_table.rs"]
pub mod wasm_stitch_table;
#[path = "wasm_stitch_tail.rs"]
pub mod wasm_stitch_tail;
use self::wasm_stitch_instance::instance_op;
#[path = "wasm_stitch_indirect.rs"]
pub mod indirect;

/// The b-jit's numeric rows: each operation's planned rows, for the walk `wasm_numeric_walk` makes.
impl NumericSink for Rows<'_, '_> {
    type Out = Vec<Planned>;

    fn binary(
        &mut self,
        instruction: WideInstruction,
        operator: Binary,
        width: Width,
        form: Form,
    ) -> Vec<Planned> {
        binary_rows(instruction, operator, width, form)
    }

    fn unary(
        &mut self,
        instruction: WideInstruction,
        operator: Unary,
        width: Width,
    ) -> Vec<Planned> {
        vec![unary_row(instruction, operator, width)]
    }

    fn test(&mut self, instruction: WideInstruction, nonzero: bool) -> Vec<Planned> {
        test_rows(instruction, nonzero)
    }

    fn add_branch(&mut self, instruction: WideInstruction) -> Vec<Planned> {
        add_branch_rows(instruction)
    }

    fn bit_field(&mut self, instruction: WideInstruction) -> Vec<Planned> {
        bit_field_rows(instruction)
    }

    fn float_binary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatBinary,
        float: Float,
    ) -> Vec<Planned> {
        vec![float_binary_row(instruction, operator, float)]
    }

    fn float_unary(
        &mut self,
        instruction: WideInstruction,
        operator: FloatUnary,
        float: Float,
    ) -> Vec<Planned> {
        vec![float_unary_row(instruction, operator, float)]
    }

    fn convert(
        &mut self,
        instruction: WideInstruction,
        operator: ScalarConversionOperator,
    ) -> Vec<Planned> {
        vec![convert_row(instruction, operator)]
    }
}
