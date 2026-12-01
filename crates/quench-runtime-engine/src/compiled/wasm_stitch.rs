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
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::wasm::{self as codes, WasmCode};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::staged::frame::WASM_HEADER_WORDS;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_instance::Instance;
use quench_runtime::staged::wasm_memory::{Access, Memory};
use quench_runtime::staged::wasm_operation::{Operand, WasmOperation};
use quench_runtime::staged::wasm_step::Step;
use quench_runtime::wasm::integer::I64BinaryOperator as Binary;
/// The high half of a 64-bit word, a 32-bit value packed above its low half.
pub(crate) const HIGH_HALF_SHIFT: u32 = 32;
/// The bit at which a request stores its immediate.
pub(crate) const REQUEST_IMM_SHIFT: u32 = 8;
/// The bit at which a table request stores its second immediate.
pub(crate) const REQUEST_SECOND_SHIFT: u32 = 24;
/// A branch-table run of at most this many cases is tested one case at a time.
const LINEAR_SEARCH_CASES: usize = 4;
/// The split of a case range at each binary-search step.
const BINARY_SEARCH_SPLIT: usize = 2;
/// The fourth hole of a row, past its three register holes: a call's length, a select's condition,
/// a memory operation's length.
pub(crate) const EXTRA_HOLE: usize = 3;
/// The holes a plain row zeroes.
const ZEROED_ROW_HOLES: usize = 3;
/// The alignment of a Wasm frame, in bytes.
pub(crate) const FRAME_ALIGN: u64 = 16;
/// The bytes a pushed return address takes.
pub(crate) const RETURN_ADDRESS_BYTES: u64 = 8;
/// The vector words each register's entry zeroing covers.
const VECTOR_WORDS_PER_REGISTER: u64 = 2;

/// The frame word a register is, past the header words.
const fn slot(register: u16) -> u64 {
    quench_bjit::call_record::REGISTER_BYTES as u64 * (WASM_HEADER_WORDS as u64 + register as u64)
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
mod plan;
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
        numeric(instruction, operation)
    }

    fn instance(&mut self, pc: usize, instruction: WideInstruction, step: Instance) -> Self::Out {
        let world = self.world;
        let (a, b) = (instruction.a(), instruction.b());
        if let Some(rows) = wasm_stitch_simd::instance(pc, instruction, step, world) {
            return Some(rows);
        }
        if let Some(registers) = step.constant_registers(instruction) {
            let value = (world.constant)(instruction.constant_index())?;
            return Some(
                registers
                    .map(|register| {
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

    fn memory(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        step: quench_runtime::staged::wasm_memory::Memory,
    ) -> Self::Out {
        memory(instruction, step)
            .or_else(|| bulk(instruction, step))
            .or_else(|| instance_op(pc, instruction, step, self.world))
    }

    fn flow(&mut self, pc: usize, instruction: WideInstruction, flow: Flow) -> Self::Out {
        let (a, b) = (instruction.a(), instruction.b());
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
                    [slot(a), slot(b), slot(instruction.c())],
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
            Flow::Table => {
                let entries = quench_runtime::bytecode::branch_table_entries(pc, instruction);
                let targets: Vec<usize> = entries
                    .map(|entry| {
                        self.instructions
                            .get(entry)
                            .map(|jump| jump.jump_target() as usize)
                    })
                    .collect::<Option<_>>()?;
                let (default, cases) = targets.split_last()?;
                Some(table(a, cases, *default))
            }
            Flow::Return => Some(vec![if self.returns {
                Planned {
                    stencil: "leave_wasm_word",
                    holes: padded_holes([slot(a)]),
                    taken: None,
                }
            } else {
                Planned {
                    stencil: "leave_wasm_void",
                    holes: padded_holes([]),
                    taken: None,
                }
            }]),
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
        let (world, a) = (self.world, instruction.a());
        match call {
            quench_runtime::staged::wasm_call::Call::Known => {
                // A tail call (its destination flagged) calls, then leaves, as the u-jit's does.
                if a & quench_runtime::bytecode::RETURN_REGISTER != 0 {
                    return wasm_stitch_tail::tail(pc, instruction, self.returns, world);
                }
                let window =
                    quench_runtime::bytecode::ImmediateLayout::call_window_base(instruction.imm());
                Some(vec![known_call(
                    a,
                    window,
                    usize::from(instruction.known_function_index()),
                    world,
                )?])
            }
            quench_runtime::staged::wasm_call::Call::IndirectTarget => {
                indirect::target(pc, self.instructions)
            }
            quench_runtime::staged::wasm_call::Call::Reference => {
                if !world.memory_stable {
                    return None;
                }
                let mut rows = indirect::reference(pc, self.instructions, world)?;
                // A flagged call returns its result: nothing follows it on this path.
                if instruction.result_flags() & quench_runtime::bytecode::RETURN_REGISTER != 0 {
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
        wasm_stitch_table::table(pc, instruction, op, self.world)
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
        wasm_stitch_gc::gc(pc, instruction, op, self.world)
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

/// The frame's bytes: the result pointer and the registers, 8 more than a multiple of 16 so the
/// entry's call of the first row is aligned (`wasm_entry.rs`).
const fn frame_bytes(registers: u16) -> u64 {
    padded_frame(slot(registers))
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

pub(crate) use quench_runtime::vm::engine_types::World;

pub(crate) use quench_runtime::vm::engine_types::IndirectSite;

pub(crate) fn stitch(
    function: &Function,
    params: usize,
    returns: bool,
    world: &World<'_>,
) -> Option<Vec<u8>> {
    stitch_naming(function, params, returns, world, &|_| false).map(|(code, _)| code)
}

/// `stitch`, with the code offset and hole value of every absolute word whose value `symbolic` names (an
/// image's symbol, which its World gave as that value): the words a loader fills (`aot_image::wasm`).
pub(crate) fn stitch_naming(
    function: &Function,
    params: usize,
    returns: bool,
    world: &World<'_>,
    symbolic: &dyn Fn(u64) -> bool,
) -> Option<(Vec<u8>, Vec<(usize, u64)>)> {
    let instructions = instructions_of(function);
    let planned = plan_rows(&instructions, returns, world)?;
    let (flat, first) = flatten_rows(planned);
    // Control never runs past the last row: it leaves.
    if !flat
        .last()
        .is_some_and(|last| last.stencil.starts_with("leave_"))
    {
        return None;
    }
    let stencils = stencils_of(&flat)?;
    let placed = place_rows(&flat, &stencils, &first);
    let trap = stitcher::library("leave_wasm_trap")?;
    let (entry, entry_holes) = entry_frame(function, params, &instructions, world)?;
    // Every row's exit is the trap leave, the routine behind the entry.
    let (code, routines, _) = stitcher::stitch_behind(
        (&entry, &entry_holes),
        &[&trap],
        &placed,
        Behind::Routine(0),
    )
    .ok()?;
    // The rows follow the entry and the trap routine (`stitch_behind`).
    let rows_at = routines
        .last()
        .map_or(entry.code.len(), |at| at + trap.code.len());
    let named = named_fields(&placed, &flat, rows_at, symbolic)?;
    Some((code, named))
}

/// The instructions of `function`, widened from its packed code.
fn instructions_of(function: &Function) -> Vec<WideInstruction> {
    function
        .code
        .iter()
        .map(|packed| function.widened(*packed))
        .collect()
}

/// The stencil of each row of `flat`, or `None` where a row names no library stencil.
fn stencils_of(flat: &[Planned]) -> Option<Vec<Stencil>> {
    flat.iter()
        .map(|planned| stitcher::library(planned.stencil))
        .collect::<Option<_>>()
}

/// The entry stencil of `function`'s frame and its holes: the parameters, the registers past
/// them (zeroed, with a v128 local's vector area), and the frame's size.
fn entry_frame(
    function: &Function,
    params: usize,
    instructions: &[WideInstruction],
    world: &World<'_>,
) -> Option<(Stencil, [u64; HOLES])> {
    // The parameters follow the instance bindings (`Function::parameter_registers`).
    let first_parameter = function.parameter_registers?;
    let past_parameters = u64::from(first_parameter) + params as u64;
    let rest = u64::from(function.registers).checked_sub(past_parameters)?;
    let vectors = wasm_stitch_simd::uses_vectors(instructions, world);
    // A v128 local starts as zero like any other: the vector area follows the registers, so the
    // entry's zeroing runs on through its two words per register.
    let rest = if vectors {
        rest + VECTOR_WORDS_PER_REGISTER * u64::from(function.registers)
    } else {
        rest
    };
    let entry = entry_stencil(params, rest)?;
    let entry_holes = padded_holes([
        wasm_stitch_simd::frame_bytes(function.registers, vectors),
        params as u64,
        rest,
        slot(first_parameter),
    ]);
    Some((entry, entry_holes))
}

/// The symbolic fields of the placed rows, each at its place in the code: `rows_at` plus its
/// offset, with the value the row's hole holds.
fn named_fields(
    placed: &[Row<'_>],
    flat: &[Planned],
    rows_at: usize,
    symbolic: &dyn Fn(u64) -> bool,
) -> Option<Vec<(usize, u64)>> {
    let named = quench_bjit::absolute_symbolic_fields(placed, |row, hole| {
        flat[row]
            .holes
            .get(hole as usize)
            .is_some_and(|value| symbolic(*value))
    })?;
    Some(
        named
            .into_iter()
            .map(|field| {
                (
                    rows_at + field.offset,
                    flat[field.row].holes[field.hole as usize],
                )
            })
            .collect(),
    )
}

/// The rows of every instruction of `instructions`, planned and rooted (`plan`, `rooted`), or `None`
/// where one has none.
fn plan_rows(
    instructions: &[WideInstruction],
    returns: bool,
    world: &World<'_>,
) -> Option<Vec<Vec<Planned>>> {
    let mut planned = Vec::with_capacity(instructions.len());
    for pc in 0..instructions.len() {
        let Some(rows) = plan(pc, instructions, returns, world) else {
            // `QUENCH_TRACE=wasm-jit` names the first instruction a function has no rows for.
            if quench_runtime::trace::Channel::WasmJit.on() {
                eprintln!(
                    "QUENCH_WASM_BJIT_REJECT pc={pc} op={:?}",
                    instructions[pc].op()
                );
            }
            return None;
        };
        planned.push(wasm_stitch_roots::rooted(
            pc,
            instructions[pc],
            rows,
            world,
        )?);
    }
    Some(planned)
}

/// The rows of all the instructions in one list, and the index of each instruction's first row
/// (and past the last). A row target becomes the row's index in the function.
fn flatten_rows(planned: Vec<Vec<Planned>>) -> (Vec<Planned>, Vec<usize>) {
    // The first row of each instruction, and past the last.
    let mut first = Vec::with_capacity(planned.len() + 1);
    let mut rows = 0;
    for rows_of in &planned {
        first.push(rows);
        rows += rows_of.len();
    }
    first.push(rows);
    let flat: Vec<Planned> = planned
        .into_iter()
        .enumerate()
        .flat_map(|(pc, rows)| {
            let first = first[pc];
            rows.into_iter().map(move |mut planned| {
                // A row target becomes the row's index in the function.
                if let Some(Target::Row(row)) = planned.taken {
                    planned.taken = Some(Target::Row(first + row));
                }
                planned
            })
        })
        .collect();
    (flat, first)
}

/// The rows to stitch, each with its stencil and the row its target names (`row_index`).
fn place_rows<'a>(flat: &'a [Planned], stencils: &'a [Stencil], first: &[usize]) -> Vec<Row<'a>> {
    flat.iter()
        .zip(stencils)
        .map(|(planned, stencil)| Row {
            stencil,
            hole: &planned.holes,
            taken: planned.taken.map(|target| row_index(target, first)),
            cold: false,
        })
        .collect()
}

/// The index of the row `target` is, a row target already being one (`stitch`).
fn row_index(target: Target, first: &[usize]) -> usize {
    match target {
        Target::Pc(pc) => first[pc],
        Target::Row(row) => row,
    }
}

#[path = "wasm_stitch_memory.rs"]
pub(crate) mod wasm_stitch_memory;
use self::wasm_stitch_memory::bulk;
#[path = "wasm_stitch_gc.rs"]
pub(crate) mod wasm_stitch_gc;
#[path = "wasm_stitch_global.rs"]
pub(crate) mod wasm_stitch_global;
#[path = "wasm_stitch_instance.rs"]
pub(crate) mod wasm_stitch_instance;
#[path = "wasm_stitch_roots.rs"]
pub(crate) mod wasm_stitch_roots;
#[path = "wasm_stitch_simd.rs"]
pub(crate) mod wasm_stitch_simd;
#[path = "wasm_stitch_simd_more.rs"]
pub(crate) mod wasm_stitch_simd_more;
#[path = "wasm_stitch_table.rs"]
pub(crate) mod wasm_stitch_table;
#[path = "wasm_stitch_tail.rs"]
pub(crate) mod wasm_stitch_tail;
use self::wasm_stitch_instance::instance_op;
#[path = "wasm_stitch_indirect.rs"]
pub(crate) mod indirect;

#[cfg(test)]
#[path = "wasm_stitch_tests.rs"]
pub(crate) mod tests;
