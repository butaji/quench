//! How each function uses the value at each of its positions (`this`, then each parameter): whether it confines it (no
//! register that may hold it lets it reach anything but the function's own frame), confines it with what its fields
//! hold (`DEEP`: a field read of it may be the followed object), or confines it but for stores into fields of `this`
//! (`INTO_THIS`: a constructor's that keeps its parameter in its object). Each is a walk of `frame_objects::confines`
//! from the parameter's home or from each `LoadThis`. A call passing a value to a confined position keeps it to the
//! caller's frame, since the callee's frame lies within it: a construction's object may then live in the caller's
//! frame across the call (argument escape: Choi, Gupta, Serrano, Sreedhar, Midkiff, "Escape analysis for Java", OOPSLA
//! 1999), and a construction it is passed to into `this` holds it (objects within objects as in partial escape
//! analysis: Stadler, Würthinger, Mössenböck, CGO 2014).
//!
//! The summaries are the greatest fixpoint over the call graph: every use starts held and is dropped where its walk
//! lets the value out, through a call too, until none changes. A recursive call that only passes the value on keeps
//! it, which holds, since no call along the cycle lets it out.
use super::frame_objects::{confines, Asks, Holders, Origin, Role, Walk};
use super::kinds::{Analysis, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{unfold, Register, Traits, WideInstruction};
use quench_runtime::staged::meaning_facts::{value_step, ValueStep};
use quench_runtime::staged::{meaning, Arguments, Callee, Receiver};
use quench_runtime::ResidualProgram;

/// The position of `this`; parameter `n` is at `n + 1`.
const THIS: usize = 0;
/// The uses of a position, each a bit at `position * USES + use`.
const CONFINED: usize = 0;
const DEEP: usize = 1;
const INTO_THIS: usize = 2;
const USES: usize = 3;

/// Per function, the uses of its positions it keeps (`USES` bits per position).
pub(super) fn confined(program: &ResidualProgram, analysis: &Analysis) -> Vec<BitSet> {
    let mut uses: Vec<BitSet> = (0..analysis.bodies.count() as u32)
        .map(|function| initial(program, analysis, function))
        .collect();
    while narrowed(program, analysis, &mut uses) {}
    uses
}

/// Every use of a reached function that catches nothing and never reads `arguments` (whose object would hold its
/// parameters), as the fixpoint's start, but `this` into `this`; none of any other.
fn initial(program: &ResidualProgram, analysis: &Analysis, function: u32) -> BitSet {
    let origin = program.function(analysis.bodies.origin(function));
    let walkable = analysis.functions[function as usize].is_some()
        && origin.handlers.is_empty()
        && !analysis.bodies.reads_arguments(function);
    let bits = (usize::from(origin.params) + 1) * USES;
    BitSet::from_fn(bits, |bit| walkable && bit != THIS * USES + INTO_THIS)
}

/// Drops each use whose walk lets its value out under `uses`: whether any was dropped.
fn narrowed(program: &ResidualProgram, analysis: &Analysis, uses: &mut [BitSet]) -> bool {
    let mut changed = false;
    for function in 0..uses.len() {
        let bits: Vec<usize> = uses[function].iter().collect();
        for bit in bits {
            if !keeps(program, (analysis, uses), function as u32, bit) {
                uses[function].remove(bit);
                changed = true;
            }
        }
    }
    changed
}

/// Whether `function` keeps the use `bit` (`position * USES + use`) under the summaries `uses`.
fn keeps(
    program: &ResidualProgram,
    (analysis, uses): (&Analysis, &[BitSet]),
    function: u32,
    bit: usize,
) -> bool {
    let (position, used) = (bit / USES, bit % USES);
    let role = if used == DEEP {
        Role::Holder
    } else {
        Role::Object
    };
    let into_this = used == INTO_THIS;
    if (position == THIS || into_this) && reads_this_unseen(analysis, function) {
        return false;
    }
    let origin = match position {
        THIS => Origin::This(role),
        parameter => {
            let homes = unfold::parameter_homes(program.function(analysis.bodies.origin(function)));
            match homes
                .iter()
                .find(|(argument, _)| usize::from(*argument) + 1 == parameter)
            {
                Some((_, home)) => Origin::Parameter(*home, role),
                // A parameter no register holds is never read.
                None => return true,
            }
        }
    };
    function_confines(
        (program, analysis, uses),
        function,
        Walk { origin, into_this },
    )
}

/// Whether `function` reads `this` where no walk sees it: a call on it (`CallThisMethod`), or a closure it makes, which
/// may capture it (an arrow's lexical `this`). A walk that follows `this` refuses such a body.
fn reads_this_unseen(analysis: &Analysis, function: u32) -> bool {
    let reads = |instruction: &WideInstruction| {
        let traits = instruction.op().traits();
        traits.has(Traits::THIS_RECEIVER) && !traits.has(Traits::THIS_FIELD_STORE)
    };
    !analysis.bodies.made(function).is_empty() || analysis.bodies.code(function).iter().any(reads)
}

/// `frame_objects::confines` of `walk` over `function`'s code, asking its solve and the summaries `uses`.
pub(super) fn function_confines(
    (program, analysis, uses): (&ResidualProgram, &Analysis, &[BitSet]),
    function: u32,
    walk: Walk,
) -> bool {
    let asks = Asks {
        calls: &|pc, instruction, held| {
            call_confines((program, analysis, uses), (function, pc), instruction, held)
        },
        kind: &|pc, register| kind_at(analysis, (function, pc), register),
        reached: &|pc| reached(analysis, (function, pc)),
    };
    confines(analysis.bodies.code(function), walk, &asks)
}

/// A call site as the summaries read it: the bodies it may run, its receiver, its argument window, and whether it
/// constructs (its receiver is the object it makes).
struct Site {
    bodies: Vec<u32>,
    receiver: Option<Register>,
    first: Register,
    count: u16,
    constructs: bool,
}

impl Site {
    /// Whether every body keeps `used` at `position`.
    fn keeps(&self, uses: &[BitSet], position: usize, used: usize) -> bool {
        let bit = position * USES + used;
        self.bodies.iter().all(|body| {
            uses.get(*body as usize)
                .is_some_and(|bits| bits.contains(bit))
        })
    }

    /// The position `register` takes: an argument's, or `THIS` for the receiver.
    fn position(&self, register: Register) -> Option<usize> {
        let argument = (register >= self.first && register - self.first < self.count)
            .then(|| usize::from(register - self.first) + 1);
        argument.or_else(|| (self.receiver == Some(register)).then_some(THIS))
    }
}

/// What the call or construction `instruction` at `pc` of `caller` does with the registers `held` follows: `None` where
/// it may let the object out, else whether its result holds the object. Each followed register it passes is the
/// receiver or an argument (`passed`).
pub(super) fn call_confines(
    (program, analysis, uses): (&ResidualProgram, &Analysis, &[BitSet]),
    (caller, pc): (u32, usize),
    instruction: WideInstruction,
    held: &Holders,
) -> Option<bool> {
    let site = site_of((program, analysis), (caller, pc), instruction, held)?;
    let mut holds = false;
    for register in unfold::read_registers(instruction).ok()? {
        if held.follows(register) {
            holds |= passed(&site, uses, held, register)?;
        }
    }
    Some(holds)
}

/// Whether passing the followed `register` at `site` keeps it, and whether the call's result then holds the object;
/// `None` where it lets it out. Every body keeps it at its position: the object confined, or stored into the
/// construction's object or a receiver that holds it; a holder confined with what its fields hold.
fn passed(site: &Site, uses: &[BitSet], held: &Holders, register: Register) -> Option<bool> {
    let position = site.position(register)?;
    if held.holders.contains(&register) {
        return site.keeps(uses, position, DEEP).then_some(false);
    }
    if site.keeps(uses, position, CONFINED) {
        return Some(false);
    }
    let into = site.constructs
        || site
            .receiver
            .is_some_and(|receiver| held.holders.contains(&receiver));
    (into && position != THIS && site.keeps(uses, position, INTO_THIS)).then_some(site.constructs)
}

/// The call site `instruction` at `pc` of `caller` is, as the staged Call row decodes it: a callee in a register the walk
/// does not follow, which the solve names (`callee_bodies`), and an argument window.
fn site_of(
    (program, analysis): (&ResidualProgram, &Analysis),
    (caller, pc): (u32, usize),
    instruction: WideInstruction,
    held: &Holders,
) -> Option<Site> {
    let ValueStep::Call(call) = value_step(meaning::performed(instruction)?) else {
        return None;
    };
    let (Callee::Register(callee), Arguments::Window { first, count }) =
        (call.callee, call.arguments)
    else {
        return None;
    };
    if held.follows(callee) {
        return None;
    }
    let constructs = call.receiver == Receiver::Allocated;
    let receiver = match call.receiver {
        Receiver::Register(receiver) => Some(receiver),
        _ => None,
    };
    let bodies = callee_bodies((program, analysis), (caller, pc), callee, constructs)?;
    Some(Site {
        bodies,
        receiver,
        first,
        count,
        constructs,
    })
}

/// The bodies a call of the closures in `callee` at `pc` of `caller` may run, or the constructor a construction of the
/// class there runs; `None` where the solve names none.
fn callee_bodies(
    (program, analysis): (&ResidualProgram, &Analysis),
    (caller, pc): (u32, usize),
    callee: Register,
    constructs: bool,
) -> Option<Vec<u32>> {
    let closures = callee_closures(analysis, (caller, pc), callee)?;
    let body = |closure: u32| {
        let body = analysis.bodies.callee(caller, pc, closure);
        match constructs {
            true => {
                super::call_emit::forwarded_constructor(program, analysis, body).unwrap_or(body)
            }
            false => body,
        }
    };
    let bodies: Vec<u32> = closures.into_iter().map(body).collect();
    (!bodies.is_empty()).then_some(bodies)
}

/// The closures the solve names for `callee` at `pc` of `caller`: a closure, or a set of them (a polymorphic call), or a
/// method of a union of classes (each class's closure, `regions::union_method_targets`). A bound closure shifts its
/// arguments past the bound ones, so it names none here.
fn callee_closures(
    analysis: &Analysis,
    (caller, pc): (u32, usize),
    callee: Register,
) -> Option<Vec<u32>> {
    let state = analysis
        .functions
        .get(caller as usize)?
        .as_ref()?
        .states
        .get(pc)?;
    match state.get(usize::from(callee))? {
        kind @ (Val::Closure(_) | Val::Closures(..)) => {
            Some(kind.closures()?.0.iter().copied().collect())
        }
        Val::Method(atom) => {
            let (mut closures, mut any) = (Vec::new(), false);
            let instruction = analysis.bodies.code(caller)[pc];
            super::regions::union_method_targets(
                &state,
                instruction,
                *atom,
                &analysis.facts,
                &mut closures,
                &mut any,
            );
            (!any).then_some(closures)
        }
        _ => None,
    }
}

/// The solve's kind of `register` on entry to `pc` of `function`.
pub(super) fn kind_at(
    analysis: &Analysis,
    (function, pc): (u32, usize),
    register: Register,
) -> Option<Val> {
    let kinds = analysis.functions.get(function as usize)?.as_ref()?;
    kinds.states.slot(pc, usize::from(register)).cloned()
}

/// Whether the solve reaches `pc` of `function`.
pub(super) fn reached(analysis: &Analysis, (function, pc): (u32, usize)) -> bool {
    analysis
        .functions
        .get(function as usize)
        .and_then(Option::as_ref)
        .is_some_and(|kinds| kinds.states.get(pc).is_some())
}
