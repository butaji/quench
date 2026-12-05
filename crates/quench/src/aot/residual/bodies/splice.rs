//! Each function's residual code with the calls the analysis unfolds spliced in: the callee's instructions in a window
//! of registers above the caller's, the call's own site on its parameter copies and return, and the code relocated to
//! where its instructions now start (`relocate`).
use super::super::inline::{self, SiteFact};
use super::super::kinds::Val;
use super::relocate::relocate;
use super::*;
use quench_runtime::bytecode::unfold::{Body, Site, Unfolded};
use quench_runtime::bytecode::{ControlFlowLayout, RETURN_REGISTER, Register};
use quench_runtime::staged::meaning;

pub(super) fn splice(
    program: &ResidualProgram,
    analysis: &Analysis,
    facts: &CalleeFacts,
    function: u32,
) -> Option<(Vec<WideInstruction>, Vec<ProgramPc>, u16, bool)> {
    let kinds = analysis.functions.get(function as usize)?.as_ref()?;
    if !spliceable(program, analysis, function) {
        return None;
    }
    let code = analysis.bodies.code(function);
    let mut top = analysis.bodies.registers(function) as u16;
    let mut unfolded: Vec<Option<(Vec<WideInstruction>, Vec<ProgramPc>)>> = vec![None; code.len()];
    let mut exposes = false;
    for (pc, instruction) in code.iter().enumerate() {
        let Some(state) = kinds.states.get(pc).and_then(Option::as_ref) else {
            continue;
        };
        let Some(planned) = call_site(facts, state, *instruction, top) else {
            continue;
        };
        if let Some(done) = unfold_planned(program, analysis, function, &planned) {
            top += done.registers;
            let call = analysis.bodies.site(function, pc);
            let sites = unfolded_sites(analysis, &planned, &done, call);
            unfolded[pc] = Some((done.code, sites));
            exposes |= makes_call(analysis.bodies.code(planned.callee));
        }
    }
    unfolded.iter().any(Option::is_some).then(|| {
        let sites = &analysis.bodies.sites[function as usize];
        let (code, sites) = relocate(code, sites, &unfolded);
        (code, sites, top, exposes)
    })
}

/// The sites of an unfolding's instructions: each the callee's instruction it is (`Unfolded::origin`), a parameter copy
/// the call's own site (it runs before the callee and calls nothing), and the returning instruction the call's.
fn unfolded_sites(
    analysis: &Analysis,
    planned: &Planned,
    done: &Unfolded,
    call: ProgramPc,
) -> Vec<ProgramPc> {
    let mut sites: Vec<ProgramPc> = done
        .origin
        .iter()
        .map(|origin| origin.map_or(call, |pc| analysis.bodies.site(planned.callee, pc as usize)))
        .collect();
    sites.resize(done.code.len(), call);
    sites
}

/// Whether `function` may be spliced: it catches nothing (its handlers' ranges name its own pcs) and has no branch table.
fn spliceable(program: &ResidualProgram, analysis: &Analysis, function: u32) -> bool {
    program
        .function(analysis.bodies.origin(function))
        .handlers
        .is_empty()
        && !analysis.bodies.code(function).iter().any(|instruction| {
            instruction.op().control_flow_layout() == ControlFlowLayout::BranchTable
        })
}

/// Whether `code` makes a call: the calls an unfolding exposes to the next round.
fn makes_call(code: &[WideInstruction]) -> bool {
    code.iter()
        .any(|instruction| quench_runtime::staged::meaning_residual::is_call_opcode(*instruction))
}

/// A call `splice` unfolds: its callee, the site it unfolds at, and whether the call returns its value (the
/// unfolding then ends by returning it, as the call did).
struct Planned {
    callee: u32,
    site: Site,
    returning: bool,
}

/// The callee of the call `instruction` at which `inline` unfolds it into the window at `base`.
// HAND-WRITTEN [op Call; dispatches per opcode or row]
// Why: decides by hand which call sites the residual compiler splices, from the call's flags and its state.
// Delete by: a call-site query on the staged Call row (its result flags and its callee fact), replacing the flag match.
fn call_site(
    facts: &CalleeFacts,
    state: &[Val],
    instruction: WideInstruction,
    base: Register,
) -> Option<Planned> {
    let returning = match instruction.result_flags() {
        0 => false,
        RETURN_REGISTER => true,
        _ => return None,
    };
    if ImmediateLayout::direct_eval(instruction.imm()) {
        return None;
    }
    let callee = inline::closure_callee(instruction, state)?;
    let receiver = state.get(usize::from(instruction.register_c()))?;
    let fact = SiteFact {
        callee,
        receiver_is_pointer: receiver.is_pointer(),
    };
    inline::inlines(facts, &fact).then(|| Planned {
        callee,
        returning,
        site: Site {
            result: instruction.result_register(),
            this: instruction.register_c(),
            window: ImmediateLayout::call_window_base(instruction.imm()),
            argc: ImmediateLayout::argument_count(instruction.imm()),
            base,
        },
    })
}

/// `planned`'s callee unfolded at its site, with the callee's own return of its value at the end where the call returns
/// it; `None` where the callee does not unfold there.
fn unfold_planned(
    program: &ResidualProgram,
    analysis: &Analysis,
    caller: u32,
    planned: &Planned,
) -> Option<Unfolded> {
    let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(planned.callee)));
    let code = inline::entry_captures(analysis, caller, planned.callee)?;
    let body = Body {
        code: &code,
        registers: analysis.bodies.registers(planned.callee) as u16,
        homes: &homes,
    };
    let mut done = unfold::unfold(body, planned.site).ok()?;
    if planned.returning {
        done.code
            .push(meaning::return_instruction(planned.site.result));
    }
    Some(done)
}
