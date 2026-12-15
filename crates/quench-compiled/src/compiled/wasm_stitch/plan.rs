//! The stitch plans: the planned rows of one wasm instruction (their stencil code and holes), the table and compare shapes a control row takes, and the planners for numeric, memory and call instructions.

use super::*;
use crate::compiled::base_region::call_plan::{Choice, choose_direct};
use crate::compiled::wasm_call_stage::KnownCallee;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::wasm_float::Float;
use quench_runtime::staged::wasm_operation::Form;
use quench_runtime::wasm::conversion::ScalarConversionOperator;
use quench_runtime::wasm::float::{
    F64BinaryOperator as FloatBinary, F64UnaryOperator as FloatUnary,
};
use quench_runtime::wasm::integer::I64UnaryOperator as Unary;

/// What one instruction places: a row of the library or a routine, its holes and the instruction
/// its taken successor is.
pub(super) struct Planned {
    pub(super) stencil: &'static str,
    pub(super) holes: [u64; HOLES],
    pub(super) taken: Option<Target>,
}

/// Where a row's taken successor is: an instruction's first row, or a row of the same
/// instruction (a table's search).
#[derive(Clone, Copy)]
pub(super) enum Target {
    Pc(usize),
    Row(usize),
}

pub(super) fn row(code: WasmCode, holes: [u64; 3], taken: Option<usize>) -> Planned {
    Planned {
        stencil: leak(codes::wasm_name(code)),
        holes: padded_holes(holes),
        taken: taken.map(Target::Pc),
    }
}

/// A conditional row on the i32 register `selector` against `value`, taken to `target`.
pub(super) fn compare(operator: Binary, selector: Register, value: u32, target: Target) -> Planned {
    Planned {
        stencil: leak(codes::wasm_name((
            codes::JUMP_IF,
            operator as u32,
            codes::W32,
            codes::IMMEDIATE,
        ))),
        holes: padded_holes([0, slot(selector), u64::from(value)]),
        taken: Some(target),
    }
}

/// The rows of a branch table on `selector`: past the cases, the default; inside, a binary
/// search down to runs of equality tests.
pub(super) fn table(selector: Register, cases: &[usize], default: usize) -> Vec<Planned> {
    let mut rows = Vec::new();
    if cases.is_empty() {
        rows.push(goto_row(default));
        return rows;
    }
    rows.push(compare(
        Binary::GreaterEqualUnsigned,
        selector,
        cases.len() as u32,
        Target::Pc(default),
    ));
    table_search(&mut rows, selector, cases, 0, cases.len());
    rows
}

/// The rows of the cases `low..high` of a branch table, appended to `rows`: a run of equality
/// tests for a short run, else a comparison that splits it in two.
fn table_search(rows: &mut Vec<Planned>, selector: Register, cases: &[usize], low: usize, high: usize) {
    if high - low <= LINEAR_SEARCH_CASES {
        for (case, &target) in cases.iter().enumerate().take(high - 1).skip(low) {
            rows.push(compare(
                Binary::Equal,
                selector,
                case as u32,
                Target::Pc(target),
            ));
        }
        rows.push(goto_row(cases[high - 1]));
        return;
    }
    let middle = (low + high) / BINARY_SEARCH_SPLIT;
    let split = rows.len();
    rows.push(compare(
        Binary::GreaterEqualUnsigned,
        selector,
        middle as u32,
        Target::Row(0),
    ));
    table_search(rows, selector, cases, low, middle);
    rows[split].taken = Some(Target::Row(rows.len()));
    table_search(rows, selector, cases, middle, high);
}

/// The row that jumps to `target`.
fn goto_row(target: usize) -> Planned {
    row(
        (codes::GOTO, 0, codes::W64, codes::REGISTER),
        [0; ZEROED_ROW_HOLES],
        Some(target),
    )
}

/// A row name, interned for the life of the process: the names are a fixed, small set.
pub(super) fn leak(name: String) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut names = NAMES
        .get_or_init(Default::default)
        .lock()
        .expect("the name table");
    if let Some(name) = names.get(&name) {
        return name;
    }
    let interned: &'static str = Box::leak(name.clone().into_boxed_str());
    names.insert(name, interned);
    interned
}

/// The shape code and the right operand's hole of a row: a register, or an immediate word.
fn operand_fields(width: Width, right: Operand) -> (u8, u64) {
    match right {
        Operand::Register(register) => (codes::REGISTER, slot(register)),
        Operand::Constant(value) => (codes::IMMEDIATE, word(width, value)),
    }
}

/// The row of a binary operation that writes `destination` from `left` and `right`.
fn binary_row(
    operator: Binary,
    width: Width,
    right: Operand,
    destination: Register,
    left: Register,
) -> Planned {
    let (shape, right) = operand_fields(width, right);
    row(
        (codes::BINARY, operator as u32, width_code(width), shape),
        [slot(destination), slot(left), right],
        None,
    )
}

/// The row of a binary operation that branches to `instruction`'s jump target when it holds.
fn branch_row(
    instruction: WideInstruction,
    operator: Binary,
    width: Width,
    left: Register,
    right: Operand,
) -> Planned {
    let (shape, right) = operand_fields(width, right);
    let target = Some(instruction.jump_target() as usize);
    row(
        (codes::JUMP_IF, operator as u32, width_code(width), shape),
        [0, slot(left), right],
        target,
    )
}

/// The rows of `operation`, or `None` for one without rows yet.
/// The rows of `operation`, or `None` for one without rows yet.
pub(super) fn numeric(
    instruction: WideInstruction,
    operation: WasmOperation,
) -> Option<Vec<Planned>> {
    Some(match operation {
        WasmOperation::Binary {
            operator,
            width,
            form,
        } => binary_rows(instruction, operator, width, form),
        WasmOperation::Unary { operator, width } => vec![unary_row(instruction, operator, width)],
        WasmOperation::Test { nonzero } => test_rows(instruction, nonzero),
        WasmOperation::AddBranch => add_branch_rows(instruction),
        WasmOperation::BitField => bit_field_rows(instruction),
        WasmOperation::FloatBinary { operator, float } => {
            vec![float_binary_row(instruction, operator, float)]
        }
        WasmOperation::FloatUnary { operator, float } => {
            vec![float_unary_row(instruction, operator, float)]
        }
        WasmOperation::Convert { operator } => vec![convert_row(instruction, operator)],
    })
}

/// The rows of `a = b op c` on a scalar of `width`: a jump where the result is taken, else the
/// result's row.
fn binary_rows(
    instruction: WideInstruction,
    operator: Binary,
    width: Width,
    form: Form,
) -> Vec<Planned> {
    if form.branches() {
        vec![branch_row(
            instruction,
            operator,
            width,
            form.left(instruction),
            form.right(instruction),
        )]
    } else {
        vec![binary_row(
            operator,
            width,
            form.right(instruction),
            instruction.register_a(),
            form.left(instruction),
        )]
    }
}

/// The row of `a = op b` on a scalar of `width`.
fn unary_row(instruction: WideInstruction, operator: Unary, width: Width) -> Planned {
    row(
        (
            codes::UNARY,
            operator as u32,
            width_code(width),
            codes::REGISTER,
        ),
        [slot(instruction.register_a()), slot(instruction.register_b()), 0],
        None,
    )
}

/// The rows of a test: a jump where `a` is nonzero (or zero).
fn test_rows(instruction: WideInstruction, nonzero: bool) -> Vec<Planned> {
    let operator = if nonzero {
        Binary::NotEqual
    } else {
        Binary::Equal
    };
    vec![branch_row(
        instruction,
        operator,
        Width::I32,
        instruction.register_a(),
        Operand::Constant(0),
    )]
}

/// The rows of `a = b + c` on i32, then a jump where the sum is nonzero.
fn add_branch_rows(instruction: WideInstruction) -> Vec<Planned> {
    vec![
        binary_row(
            Binary::Add,
            Width::I32,
            Operand::Constant(i64::from(instruction.c() as i16)),
            instruction.register_a(),
            instruction.register_b(),
        ),
        branch_row(
            instruction,
            Binary::NotEqual,
            Width::I32,
            instruction.register_a(),
            Operand::Constant(0),
        ),
    ]
}

/// The rows of the bit-field extract `a = (b >> c) & imm` on i32.
fn bit_field_rows(instruction: WideInstruction) -> Vec<Planned> {
    vec![
        binary_row(
            Binary::ShiftRightUnsigned,
            Width::I32,
            Operand::Constant(i64::from(instruction.c() as i16)),
            instruction.register_a(),
            instruction.register_b(),
        ),
        binary_row(
            Binary::And,
            Width::I32,
            Operand::Constant(i64::from(instruction.imm() as i32)),
            instruction.register_a(),
            instruction.register_a(),
        ),
    ]
}

/// The row of `a = b op c` on floats.
fn float_binary_row(instruction: WideInstruction, operator: FloatBinary, float: Float) -> Planned {
    row(
        (
            codes::FLOAT_BINARY,
            operator as u32,
            float_code(float),
            codes::REGISTER,
        ),
        [
            slot(instruction.register_a()),
            slot(instruction.register_b()),
            slot(instruction.register_c()),
        ],
        None,
    )
}

/// The row of `a = op b` on a float.
fn float_unary_row(instruction: WideInstruction, operator: FloatUnary, float: Float) -> Planned {
    row(
        (
            codes::FLOAT_UNARY,
            operator as u32,
            float_code(float),
            codes::REGISTER,
        ),
        [slot(instruction.register_a()), slot(instruction.register_b()), 0],
        None,
    )
}

/// The row of `a = op b`, a conversion between scalar types.
fn convert_row(instruction: WideInstruction, operator: ScalarConversionOperator) -> Planned {
    row(
        (codes::CONVERT, operator as u32, codes::W64, codes::REGISTER),
        [slot(instruction.register_a()), slot(instruction.register_b()), 0],
        None,
    )
}

/// The code of a scalar access in the row library (`ACCESSES`).
pub(super) fn access_code(access: Access) -> Option<u32> {
    let ty = match access.ty {
        quench_runtime::WasmType::I32 => codes::T_I32,
        quench_runtime::WasmType::I64 => codes::T_I64,
        quench_runtime::WasmType::F32 => codes::T_F32,
        quench_runtime::WasmType::F64 => codes::T_F64,
        _ => return None,
    };
    codes::ACCESSES
        .iter()
        .position(|&code| code == (ty, access.bytes, access.signed))
        .map(|index| index as u32)
}

/// The rows of a load or store of the memory the frame runs over: `a = load[b][c + imm]`,
/// `store[b][c + imm] = a`, `b` naming that memory (`plan` admits no other binding). An offset
/// past 31 bits, which the row's 32-bit hole cannot hold, has none.
pub(super) fn memory(instruction: WideInstruction, memory: Memory) -> Option<Vec<Planned>> {
    let (kind, access) = match memory {
        Memory::Load(access) => (codes::LOAD, access),
        Memory::Store(access) => (codes::STORE, access),
        _ => return None,
    };
    let offset = instruction.imm();
    (offset <= i32::MAX as u32).then_some(())?;
    let holes = [
        slot(instruction.register_a()),
        slot(instruction.register_c()),
        u64::from(offset),
    ];
    Some(vec![row(
        (kind, access_code(access)?, codes::W64, codes::REGISTER),
        holes,
        None,
    )])
}

/// The row of a direct call (`Call::Known`) of the defined function `callee`: the result to
/// `destination`, the arguments from `window`. A stitched callee is called through its entry cell
/// (`CALL`). An unstitched one runs in the VM through the callout (`CALL_VM`: its index in hole
/// FOURTH, the callout in hole B, the length's offset in hole A's high word). The VM may grow the
/// memory, so that row is planned only where the base is stable.
pub(super) fn known_call(
    destination: Register,
    window: Register,
    (callee, argc): (usize, u16),
    world: &World<'_>,
) -> Option<Planned> {
    let length = u64::try_from(CONTEXT_MEMORY_LENGTH).ok()?;
    let cell = (world.callee)(callee);
    let direct = choose_direct(argc, cell.map(|_| &KnownCallee));
    if let (Choice::Direct, Some(cell)) = (direct, cell) {
        return Some(direct_call_row(
            destination,
            window,
            cell,
            length,
            callee,
            world,
        ));
    }
    if !world.memory_stable {
        return None;
    }
    vm_call_row(destination, window, callee, length, world)
}

/// The row of a call to a callee whose body is compiled here, at `cell`: it keeps the memory's
/// base and length where the callee cannot grow the memory, else it reloads them.
fn direct_call_row(
    destination: Register,
    window: Register,
    cell: u64,
    length: u64,
    callee: usize,
    world: &World<'_>,
) -> Planned {
    let holes = [slot(destination), slot(window), cell];
    // A callee that may grow the memory makes the row reload the base and length: the length
    // comes from the context, at hole `HOLE_FOURTH` (`reload_memory`, `wasm_rows.rs`). One that
    // cannot keeps them (`CALL_KEEP`), and its row reads no length.
    if world.grows_memory.len() > callee && !world.grows_memory.contains(callee) {
        return row(
            (codes::CALL_KEEP, 0, codes::W64, codes::REGISTER),
            holes,
            None,
        );
    }
    let mut call = row((codes::CALL, 0, codes::W64, codes::REGISTER), holes, None);
    call.holes[EXTRA_HOLE] = length;
    call
}

/// The row of a call through the VM's call helper, for a callee the VM resolves at `callee`.
fn vm_call_row(
    destination: Register,
    window: Register,
    callee: usize,
    length: u64,
    world: &World<'_>,
) -> Option<Planned> {
    let holes = [
        slot(destination),
        slot(window) | length << HIGH_HALF_SHIFT,
        world.vm_call,
        u64::try_from(callee).ok()?,
    ];
    let name = leak(codes::wasm_name((
        codes::CALL_VM,
        0,
        codes::W64,
        codes::REGISTER,
    )));
    Some(Planned {
        stencil: name,
        holes: padded_holes(holes),
        taken: None,
    })
}

/// The rows of the instruction at `pc`, or `None` where one has no rows yet. `constant` gives a
/// constant's frame word, `None` for one a row cannot hold (a vector); `memory_slot` is the
/// instance binding of the memory the entry passes (`WasmEntry`'s base and length), whose
/// binding instruction then places nothing.
pub(super) fn plan(
    pc: usize,
    instructions: &[WideInstruction],
    returns: bool,
    world: &World<'_>,
) -> Option<Vec<Planned>> {
    let instruction = instructions[pc];
    let Some(step) = Step::of(instruction.op(), instruction.imm()) else {
        return wasm_stitch_simd_more::simd_more(pc, instruction, world);
    };
    quench_runtime::staged::wasm_step::dispatch(
        &mut Rows {
            instructions,
            returns,
            world,
        },
        pc,
        instruction,
        step,
    )
}
