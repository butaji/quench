//! The analysis driver: thresholds, unbound names and the specialization rounds behind `analyze`.
use super::*;

/// The most specialized copies of callees (`super::super::bodies::Specialized`) a program takes.
const MOST_COPIES: usize = 16;

std::thread_local! {
    /// The thresholds a widening bound stops at (`widened`), sorted, set by `analyze` for its run: every int32
    /// constant of the program, and the ones it compares a value with (`compared_constants`), which the late rounds of
    /// a solve keep (`LATE_WIDENING`).
    pub(super) static THRESHOLDS: std::cell::RefCell<[Vec<i64>; 2]> = const { std::cell::RefCell::new([Vec::new(), Vec::new()]) };
    /// Whether the solve under way has run `tier_policy::RESIDUAL_THRESHOLD_ROUNDS` rounds past the last one that
    /// reached a new function: its widening stops only at compared constants.
    pub(super) static LATE_WIDENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The atoms of the names the program reads that no binding of the engine's realm holds (`super::super::unbound`), set
    /// by `analyze` for its run: a read of one raises its ReferenceError, and `typeof` of one is `"undefined"`.
    static UNBOUND: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether global name `atom` is one no binding of the engine's realm holds (`UNBOUND`).
pub(in crate::aot::residual) fn unbound(atom: u32) -> bool {
    UNBOUND.with(|cell| cell.borrow().contains(&atom))
}

/// Whether `instruction` reads a name no binding holds outside `typeof`: it raises that name's ReferenceError, and
/// nothing runs past it.
pub(in crate::aot::residual) fn raises_unbound(instruction: WideInstruction) -> bool {
    // The throwing name reads are the rows that decode under a proof of the name (`Operation::decode_load_name`).
    quench_runtime::staged::Operation::<(), ()>::decode_load_name(instruction, ()).is_some()
        && unbound(instruction.atom_index())
}

/// The int32 constants `program` compares a value with (an operand of a comparison jump): where a counter's growth
/// stops being proved, so the thresholds a widening bound stops at (`widened`). A constant the program only computes
/// with bounds nothing, and a bound that stopped at it would only cost the solve a round per constant.
fn compared_constants(program: &ResidualProgram) -> Vec<i64> {
    (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().value_step() == Some(ValueStep::CompareJump))
        .flat_map(|instruction| [instruction.operand_b(), instruction.operand_c()])
        .filter(|operand| operand.kind() == Some(OperandKind::Constant))
        .filter_map(
            |operand| match program.constants.get(usize::from(operand.payload())) {
                Some(Constant::Number(number)) if is_int32(*number) => Some(*number as i64),
                _ => None,
            },
        )
        .collect()
}

/// Sets `THRESHOLDS` for a run over `program`: its int32 constants, and those it compares with.
fn set_thresholds(program: &ResidualProgram) {
    let all = program
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::Number(number) if is_int32(*number) => Some(*number as i64),
            _ => None,
        });
    let thresholds = [all.collect(), compared_constants(program)].map(|mut list: Vec<i64>| {
        list.sort_unstable();
        list.dedup();
        list
    });
    THRESHOLDS.with(|cell| *cell.borrow_mut() = thresholds);
}

/// The kinds of `program`, or why it is not residual: solved over its own instructions, then again
/// over them with every call of a small leaf closure the first solution names unfolded
/// (`super::super::bodies::Bodies::unfolded`), where that solution holds. `stdin_alone` is the build-time proof
/// that standard input is the program's sole pending source (`stdin_lines`). `aligned` reorders the fields of
/// unions' classes so they share places (`super::super::union::align_fields`).
pub(in crate::aot::residual) fn analyze(
    program: &mut ResidualProgram,
    stdin_alone: bool,
) -> Result<Analysis, String> {
    super::super::stdin_lines::begin(stdin_alone);
    set_thresholds(program);
    record_unbound(program);
    let first = solve_with_copies(program)?;
    // Capture reads of bindings that hold one constant fold to the constant, and the program is solved again.
    let solved = match super::super::bodies::Bodies::folded(program, &first) {
        Some(bodies) => analyze_bodies(program, bodies, &mut Vec::new()).unwrap_or(first),
        None => first,
    };
    let solved = unfold_rounds(program, solved);
    // The joins past the solve (the emitter's) stop at thresholds again.
    LATE_WIDENING.with(|cell| cell.set(false));
    Ok(solved)
}

/// Records the atoms of the names the program reads that no binding of the engine's realm holds (`UNBOUND`), asking the
/// realm once, at this edge.
fn record_unbound(program: &ResidualProgram) {
    let read = unheld_reads(program);
    let names: Vec<&str> = read
        .iter()
        .filter_map(|atom| program.atoms.get(*atom as usize).map(|name| name.as_ref()))
        .collect();
    let unbound = super::super::unbound(&names);
    let atoms: Vec<u32> = read
        .iter()
        .zip(&names)
        .filter(|(_, name)| unbound.iter().any(|free| free == *name))
        .map(|(atom, _)| *atom)
        .collect();
    UNBOUND.with(|cell| *cell.borrow_mut() = atoms);
}

/// The sorted atoms of the names the program reads that the residual does not hold (`super::super::ops::host_name`).
fn unheld_reads(program: &ResidualProgram) -> Vec<u32> {
    let mut read: Vec<u32> = (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().loads_name())
        .map(|instruction| instruction.atom_index())
        .filter(|atom| {
            program
                .atoms
                .get(*atom as usize)
                .is_some_and(|name| super::super::ops::host_name(name).is_none())
        })
        .collect();
    read.sort_unstable();
    read.dedup();
    read
}

/// The first solution of `program` over its own instructions. A call site whose arguments clash with the callee's other
/// calls gets a copy of the callee, and the program is solved again: each round adds copies, so it ends within
/// `MOST_COPIES`.
fn solve_with_copies(program: &mut ResidualProgram) -> Result<Analysis, String> {
    let mut clones: Vec<super::super::bodies::Specialized> = Vec::new();
    loop {
        let mut splits = Vec::new();
        let bodies = super::super::bodies::Bodies::of(program, &clones).unrolled(program);
        match analyze_bodies(program, bodies, &mut splits) {
            Ok(analysis) => return Ok(analysis),
            Err(reason) => {
                splits.retain(|split| !clones.contains(split));
                let copies = super::super::bodies::copies_of(&clones).len()
                    + super::super::bodies::copies_of(&splits).len();
                if splits.is_empty() || copies > MOST_COPIES {
                    return Err(reason);
                }
                clones.extend(splits);
            }
        }
    }
}

/// `lower` of the analysis of the program `specialized` makes. Where the lowering declines a union whose classes keep
/// a field at different places, the same analysis lowers again with its layouts aligned (`super::super::union::align_fields`): the
/// layout is the one fact the alignment changes, so no solve runs twice. A program that lowers as it is keeps its
/// layout.
pub(in crate::aot::residual) fn lowered<T>(
    specialized: impl FnOnce() -> Result<ResidualProgram, String>,
    stdin_alone: bool,
    lower: impl Fn(&ResidualProgram, &Analysis) -> Result<T, String>,
) -> Result<T, String> {
    let mut program = specialized()?;
    let mut analysis = analyze(&mut program, stdin_alone)?;
    match lower(&program, &analysis) {
        // A lowering that found a split field (`Analysis::split_fields`) asks for aligned layouts.
        Err(_) if analysis.split_fields.get() => {
            super::super::union::align_fields(&mut analysis.facts, &analysis.functions);
            analysis.split_fields.set(false);
            lower(&program, &analysis)
        }
        built => built,
    }
}

/// The analysis of kinds that settled with no refusal: the stdin confinement checked, regions marked and tags read.
pub(in crate::aot::residual) fn settled(
    program: &ResidualProgram,
    entry: u32,
    bodies: super::super::bodies::Bodies,
    mut functions: Vec<Option<FunctionKinds>>,
    facts: super::super::heap::Facts,
) -> Result<Analysis, String> {
    super::super::stdin_lines::confined(program, &bodies, &functions, &facts)?;
    super::super::regions::mark_regions(&bodies, &mut functions, &facts);
    let tagged = super::super::union::tagged(&functions, &facts);
    let closure_tags = closure_tags(&functions, &facts)?;
    Ok(Analysis {
        entry,
        bodies,
        functions,
        facts,
        tagged,
        closure_tags,
        split_fields: std::cell::Cell::new(false),
    })
}

/// Every blocker at once, so one compile names each: the instructions the settled `functions` refuse
/// (`FunctionKinds::refusals`) and the functions whose solve declined as a whole (`declines`).
pub(in crate::aot::residual) fn refused(
    functions: &[Option<FunctionKinds>],
    declines: &super::super::declines::Declines,
) -> Result<(), String> {
    let refusals: Vec<String> = functions
        .iter()
        .flatten()
        .flat_map(|kinds| kinds.refusals.iter().cloned())
        .chain(declines.reasons())
        .collect();
    match refusals.is_empty() {
        true => Ok(()),
        false => Err(refusals.join("; ")),
    }
}

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`host::shared_vm::commonjs::WRAPPER_PREFIX`).
// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches the MakeClosure, LoadConst and Return opcodes to check a program is one module body.
// Delete by: a module-body fact minted at publish (an edge fact) replaces this shape check.
pub(in crate::aot::residual) fn module_body(program: &ResidualProgram) -> Result<u32, String> {
    // An ES module's body is the program's own function.
    if program.kind == quench_runtime::bytecode::ProgramKind::Module {
        return Ok(0);
    }
    let code: Vec<WideInstruction> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if is_make_closure_opcode(*make)
                && rest
                    .iter()
                    .all(|i| is_load_const_opcode(*i) || is_return_opcode(*i)) =>
        {
            Ok(make.imm())
        }
        _ => Err("a program that is not one module body".into()),
    }
}
