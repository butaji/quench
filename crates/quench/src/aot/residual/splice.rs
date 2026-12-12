//! The unfolding of calls into their callers (`unfolded`): each function's code with every call `inline`
//! unfolds replaced by its callee's code, the callee's own calls unfolded first, so one splicing reaches every level a
//! cycle-free call chain has.
use super::bodies::{Bodies, ProgramPc, relocate, retargeted, starts_of};
use super::inline::{self, CalleeFacts, SiteFact};
use super::kinds::{Analysis, Val};
use quench_runtime::bytecode::unfold::{self, Body, Site, Unfolded};
use quench_runtime::bytecode::{
    ConstructArguments, ControlFlowLayout, ImmediateLayout, RETURN_REGISTER, Register,
    ResidualProgram, Traits, WideInstruction,
};
use quench_runtime::staged::meaning;

/// `analysis`'s bodies with each call it names a small leaf closure at unfolded (`unfolded_into`).
pub(super) fn unfolded(program: &ResidualProgram, analysis: &Analysis) -> Option<Bodies> {
    let (bodies, any) = unfolded_into(analysis.bodies.clone(), program, analysis);
    any.then_some(bodies)
}

/// `bodies` with each call `analysis` names a small leaf closure at unfolded, and whether any call unfolds. Only a
/// program function whose code `bodies` share with `analysis`'s unfolds. A call that runs a copy (`Bodies::copy_sites`)
/// stays a call, and its site moves with its instruction (`Bodies::set_spliced`).
pub(super) fn unfolded_into(
    mut bodies: Bodies,
    program: &ResidualProgram,
    analysis: &Analysis,
) -> (Bodies, bool) {
    let facts = CalleeFacts::of(program, analysis);
    let copied = bodies.copy_sites();
    let mut spliced: Vec<Option<Option<Spliced>>> = vec![None; analysis.bodies.count()];
    for function in 0..program.function_count() as u32 {
        splice((program, analysis, &facts, &copied), function, &mut spliced);
    }
    let mut any = false;
    for (function, body) in spliced.into_iter().enumerate() {
        if let Some(Some(body)) =
            body.filter(|_| shares_code(&bodies, &analysis.bodies, function as u32))
        {
            bodies.set_spliced(function, body);
            any = true;
        }
    }
    bodies.relist_literals();
    (bodies, any)
}

/// Whether `function` runs in `bodies` the code `other` gives it.
fn shares_code(bodies: &Bodies, other: &Bodies, function: u32) -> bool {
    let words = |code: &[WideInstruction]| {
        code.iter()
            .map(|instruction| instruction.words())
            .collect::<Vec<_>>()
    };
    words(bodies.code(function)) == words(other.code(function))
}

/// The program, its solve, its callees' facts, and the (caller, pc) of each call that runs a copy.
type Cx<'a> = (
    &'a ResidualProgram,
    &'a Analysis,
    &'a CalleeFacts,
    &'a [(u32, u32)],
);

/// Records in `spliced` the code of `function` with its calls unfolded (`spliced_body`), each callee's first: a copy
/// keeps its own.
fn splice(cx: Cx<'_>, function: u32, spliced: &mut [Option<Option<Spliced>>]) {
    if spliced[function as usize].is_some() {
        return;
    }
    let body = (function < cx.0.function_count() as u32)
        .then(|| spliced_body(cx, function, spliced))
        .flatten();
    spliced[function as usize] = Some(body);
}

/// `function`'s code with each call `inline` unfolds replaced by its callee's spliced code; `None` where none unfolds.
fn spliced_body(
    cx: Cx<'_>,
    function: u32,
    spliced: &mut [Option<Option<Spliced>>],
) -> Option<Spliced> {
    let (program, analysis, ..) = cx;
    if !spliceable(program, analysis, function) {
        return None;
    }
    let code = analysis.bodies.code(function);
    let (base, mut window) = (analysis.bodies.registers(function) as u16, 0);
    let mut unfolded: Vec<Option<(Vec<WideInstruction>, Vec<ProgramPc>)>> = vec![None; code.len()];
    let mut allocating: Vec<Vec<u32>> = vec![Vec::new(); code.len()];
    for pc in 0..code.len() {
        if let Some(unfolding) = unfolded_call(cx, (function, pc), base, spliced) {
            window = window.max(unfolding.registers);
            unfolded[pc] = Some((unfolding.code, unfolding.sites));
            allocating[pc] = unfolding.allocating;
        }
    }
    unfolded.iter().any(Option::is_some).then(|| {
        let sites = analysis.bodies.sites(function);
        let (code, sites) = relocate(code, sites, &unfolded);
        let starts = starts_of(&unfolded);
        Spliced {
            code,
            sites,
            registers: base + window,
            allocating: relocated_allocating(
                analysis.bodies.allocating(function),
                &allocating,
                &starts,
            ),
            starts,
        }
    })
}

/// The pcs, in a spliced code, of its constructions that only allocate: the code's own (`own`, by their pcs before the
/// splicing) where they stay, and each unfolding's (`unfolded`, local to it) where it starts (`starts`).
fn relocated_allocating(own: &[u32], unfolded: &[Vec<u32>], starts: &[u32]) -> Vec<u32> {
    let kept = own
        .iter()
        .filter(|pc| unfolded[**pc as usize].is_empty())
        .map(|pc| starts[*pc as usize]);
    let mut all: Vec<u32> = kept
        .chain(
            unfolded
                .iter()
                .enumerate()
                .flat_map(|(pc, local)| local.iter().map(move |at| starts[pc] + at)),
        )
        .collect();
    all.sort_unstable();
    all
}

/// A call unfolded at its site: its code, their sites, the registers it takes, and the pcs of its code's constructions
/// that only allocate (`Bodies::allocates_only`).
struct Unfolding {
    code: Vec<WideInstruction>,
    sites: Vec<ProgramPc>,
    registers: u16,
    allocating: Vec<u32>,
}

/// The call at `pc` of `function` unfolded into the window at `base`: its code, their sites and the registers it takes;
/// `None` where `inline` keeps the call or the call runs a copy. A construction keeps its instruction, which then only
/// allocates the object, and unfolds its constructor's body after it, on the object as its `this`.
fn unfolded_call(
    cx: Cx<'_>,
    (function, pc): (u32, usize),
    base: Register,
    spliced: &mut [Option<Option<Spliced>>],
) -> Option<Unfolding> {
    let (program, analysis, facts, copied) = cx;
    if copied.contains(&(function, pc as u32)) {
        return None;
    }
    let instruction = analysis.bodies.code(function)[pc];
    let planned = planned_at(
        (program, analysis, facts),
        (function, pc),
        instruction,
        base,
    )?;
    splice(cx, planned.callee, spliced);
    let callee = callee_body(analysis, planned.callee, spliced);
    let mut done = unfold_planned(program, analysis, (function, &callee), &planned)?;
    let allocating = allocating_after(&mut done, (&callee, instruction), planned.allocates);
    let sites = unfolded_sites(callee.sites, &done, analysis.bodies.site(function, pc));
    Some(Unfolding {
        code: done.code,
        sites,
        registers: done.registers,
        allocating,
    })
}

/// The unfolding planned at `at`: a call's callee, else a construction's constructor.
fn planned_at(
    (program, analysis, facts): (&ResidualProgram, &Analysis, &CalleeFacts),
    (function, pc): (u32, usize),
    instruction: WideInstruction,
    base: Register,
) -> Option<Planned> {
    let state = analysis
        .functions
        .get(function as usize)?
        .as_ref()?
        .states
        .get(pc)?;
    call_site(facts, &state, (function, pc), instruction, base).or_else(|| {
        construct_site(
            (program, analysis, facts),
            &state,
            (function, pc),
            instruction,
            base,
        )
    })
}

/// The pcs of `done`'s constructions that only allocate: the callee's own, where they land, and for a construction
/// (`allocates`) the construction itself, put first with every jump of the unfolding past it.
fn allocating_after(
    done: &mut Unfolded,
    (callee, instruction): (&CalleeCode<'_>, WideInstruction),
    allocates: bool,
) -> Vec<u32> {
    let landed = done.origin.iter().enumerate();
    let mut allocating: Vec<u32> = landed
        .filter(|(_, origin)| origin.is_some_and(|at| callee.allocating.binary_search(&at).is_ok()))
        .map(|(at, _)| at as u32)
        .collect();
    if allocates {
        done.code = std::iter::once(instruction)
            .chain(
                done.code
                    .iter()
                    .map(|inner| retargeted(*inner, &|local| local + 1)),
            )
            .collect();
        done.origin.insert(0, None);
        allocating = std::iter::once(0)
            .chain(allocating.iter().map(|at| at + 1))
            .collect();
    }
    allocating
}

/// A function's code as a caller unfolds it: with its own calls unfolded where they fit, else as it is.
#[derive(Clone)]
pub(super) struct Spliced {
    pub(super) code: Vec<WideInstruction>,
    pub(super) sites: Vec<ProgramPc>,
    /// The caller's registers and the widest unfolding's window above them: every unfolding takes that one window, as
    /// an unfolded body runs whole within its call, so its registers are dead past it and the next body names them
    /// afresh.
    pub(super) registers: u16,
    /// Where each instruction of the code before the splicing starts in it (`bodies::starts_of`).
    pub(super) starts: Vec<u32>,
    /// The pcs of its constructions that only allocate (`Bodies::allocates_only`), sorted.
    pub(super) allocating: Vec<u32>,
}

/// The code a call of `callee` unfolds: its spliced code, its own calls unfolded too (`inline` bounds the callee by its own
/// length, so a chain of short leaves unfolds whole), else its own.
fn callee_body<'a>(
    analysis: &'a Analysis,
    callee: u32,
    spliced: &'a [Option<Option<Spliced>>],
) -> CalleeCode<'a> {
    match &spliced[callee as usize] {
        Some(Some(body)) => CalleeCode {
            code: &body.code,
            sites: &body.sites,
            registers: body.registers,
            allocating: &body.allocating,
        },
        _ => CalleeCode {
            code: analysis.bodies.code(callee),
            sites: analysis.bodies.sites(callee),
            registers: analysis.bodies.registers(callee) as u16,
            allocating: analysis.bodies.allocating(callee),
        },
    }
}

/// A callee's code as a call unfolds it (`callee_body`), borrowed from the bodies or the splicing.
struct CalleeCode<'a> {
    code: &'a [WideInstruction],
    sites: &'a [ProgramPc],
    registers: u16,
    allocating: &'a [u32],
}

/// The sites of an unfolding's instructions: each the callee's instruction it is (`Unfolded::origin`), a parameter copy
/// the call's own site (it runs before the callee and calls nothing), and the returning instruction the call's.
fn unfolded_sites(callee: &[ProgramPc], done: &Unfolded, call: ProgramPc) -> Vec<ProgramPc> {
    let mut sites: Vec<ProgramPc> = done
        .origin
        .iter()
        .map(|origin| origin.map_or(call, |pc| callee[pc as usize]))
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

/// A call `splice` unfolds: its callee, the site it unfolds at, and whether the call returns its value (the
/// unfolding then ends by returning it, as the call did).
struct Planned {
    callee: u32,
    site: Site,
    returning: bool,
    /// Whether the call is a construction, which keeps its instruction to allocate the object (`unfolded_call`).
    allocates: bool,
}

/// The callee of the call `instruction` at which `inline` unfolds it into the window at `base`.
// HAND-WRITTEN [op Call; dispatches per opcode or row]
// Why: decides by hand which call sites the residual compiler splices, from the call's flags and its state.
// Delete by: a call-site query on the staged Call row (its result flags and its callee fact), replacing the flag match.
fn call_site(
    facts: &CalleeFacts,
    state: &[Val],
    at: (u32, usize),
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
        at,
    };
    inline::inlines(facts, &fact).then(|| Planned {
        callee,
        returning,
        allocates: false,
        site: Site {
            result: instruction.result_register(),
            this: instruction.register_c(),
            window: ImmediateLayout::call_window_base(instruction.imm()),
            argc: ImmediateLayout::argument_count(instruction.imm()),
            base,
        },
    })
}

/// The constructor a construction `instruction` at `at` unfolds into the window at `base`, after the construction: a
/// closure's construction of a plain register window, whose constructor (the class's body, or the method its forwarding
/// runs, `call_emit::forwarded_constructor`) `inline` unfolds with the object as its `this`. Its value is the object, so
/// the constructor's own return goes to the first register of the unfoldings' window, dead past it.
fn construct_site(
    (program, analysis, facts): (&ResidualProgram, &Analysis, &CalleeFacts),
    state: &[Val],
    at: (u32, usize),
    instruction: WideInstruction,
    base: Register,
) -> Option<Planned> {
    if !instruction.op().traits().has(Traits::CONSTRUCTION) || instruction.result_flags() != 0 {
        return None;
    }
    let ConstructArguments::Registers(window) = instruction.construct_arguments() else {
        return None;
    };
    let Val::Closure(class) = state.get(usize::from(instruction.register_b()))? else {
        return None;
    };
    let body = analysis.bodies.callee(at.0, at.1, *class);
    let callee = super::call_emit::forwarded_constructor(program, analysis, body).unwrap_or(body);
    let fact = SiteFact {
        callee,
        receiver_is_pointer: true,
        at,
    };
    inline::inlines(facts, &fact).then(|| Planned {
        callee,
        returning: false,
        allocates: true,
        site: Site {
            result: base,
            this: instruction.result_register(),
            window: window.base,
            argc: window.count,
            base,
        },
    })
}

/// `planned`'s callee unfolded at its site, with the callee's own return of its value at the end where the call returns
/// it; `None` where the callee does not unfold there.
fn unfold_planned(
    program: &ResidualProgram,
    analysis: &Analysis,
    (caller, callee): (u32, &CalleeCode<'_>),
    planned: &Planned,
) -> Option<Unfolded> {
    let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(planned.callee)));
    let code = inline::entry_captures(analysis, (caller, planned.callee), callee.code)?;
    let (code, registers) = inline::registered_locals(&code, callee.registers)?;
    let body = Body {
        code: &code,
        registers,
        homes: &homes,
    };
    let mut done = unfold::unfold(body, planned.site).ok()?;
    if planned.returning {
        done.code
            .push(meaning::return_instruction(planned.site.result));
    }
    Some(done)
}
