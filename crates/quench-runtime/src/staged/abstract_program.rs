//! The abstract solve of a closed program: each reached function solved by its rows
//! (`abstract_flow`) from the join of the frames its calls enter it with, each call defining its
//! result as the join of what its callees return, to the program's fixpoint. A callee is what the
//! call's callee word names: the closures its allocation sites make, or the function the record
//! names. Closed projection separates calls by a proven static argument. The
//! context-insensitive view joins the same transfers into one summary per source.

mod module_roots;
mod prepared;
mod readers;
use prepared::Solution;
mod closed;
mod limits;
mod scalarize;
mod sequences;
mod views;
pub use closed::{Kernel, Reduction};
mod observers;
mod worklist;
pub(super) use readers::{Location, Readers};

use super::DecodeContext;
use super::abstract_bindings::Stored;
use super::abstract_flow::{Body, Count, Solved};
use super::abstract_frame::{AbstractFrame, Effect, Slot};
use super::abstract_objects::records;
use super::abstract_stage::Abstract;
use super::edge_checks::EdgeCheck;
use super::exits::Exits;
use super::program_set::ProgramSet;
use crate::bitset::BitSet;
use crate::bytecode::Atom;
use crate::bytecode::ResidualProgram;
use quench_facts::ids::TextId;
use quench_facts::thrown::Caught;

pub use module_roots::solve_modules;
use worklist::solve_worklist;

use crate::typed_ir::Type;

/// The closures `slot` names: the function of each site it names, where every site is a closure; `None` where any
/// site makes no closure. An empty slot names no closure, so `Some(vec![])`.
pub(super) fn closures(stage: &Abstract, slot: Slot) -> Option<Vec<u32>> {
    stage
        .sites(slot.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            crate::staged::Allocation::Closure { function } => Some(function),
            _ => None,
        })
        .collect()
}

/// The global functions a call effect enters, as the solve names them: the source of the one body a `Direct` call
/// enters, or the closures a `Callee` slot names when it is only records (`records`), since any other value may be
/// code the solve does not see. `None` where the effect names no such set; a caller treats that as an escape.
pub(super) fn callees_of(
    stage: &Abstract,
    solved: &[Option<Solved>],
    effect: Option<Effect>,
) -> Option<Vec<u32>> {
    match effect? {
        Effect::Direct(body) | Effect::Super(body) => {
            Some(vec![solved.get(body as usize)?.as_ref()?.source])
        }
        Effect::Callee(slot) => {
            let functions = closures(stage, slot)?;
            (!functions.is_empty() && records(stage, slot)).then_some(functions)
        }
        _ => None,
    }
}

/// The one function a value names where the solve proves it a closure of one function alone: the build holds it
/// whole (its environment is the program's own), so no word carries it.
#[cold]
pub fn closure(stage: &Abstract, slot: Slot) -> Option<u32> {
    if slot.ty == Type::NEVER
        || !slot
            .ty
            .is_subtype(Type::language(crate::ValueType::Function))
    {
        return None;
    }
    let mut functions = stage
        .sites(slot.value)
        .iter()
        .map(|&site| match stage.allocation(site) {
            crate::staged::Allocation::Closure { function } => Some(function),
            crate::staged::Allocation::Empty { .. }
            | crate::staged::Allocation::Array { .. }
            | crate::staged::Allocation::ArrayOf { .. }
            | crate::staged::Allocation::RegExp { .. }
            | crate::staged::Allocation::ConstArray { .. }
            | crate::staged::Allocation::ObjectPair { .. }
            | crate::staged::Allocation::ObjectLiteral { .. }
            | crate::staged::Allocation::Template { .. }
            | crate::staged::Allocation::Concat { .. } => None,
        });
    let first = functions.next()??;
    functions
        .all(|function| function == Some(first))
        .then_some(first)
}

/// One static argument partitions a function's incoming frames. Choosing
/// one position avoids a Cartesian product, even on recursive paths.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Argument {
    Text {
        position: usize,
        literal: TextId,
    },
    View {
        position: usize,
        site: super::abstract_stage::Site,
    },
}

impl Argument {
    #[cold]
    fn of(stage: &Abstract, args: &[Slot]) -> Option<Self> {
        let string = Type::language(crate::ValueType::String);
        let object = Type::language(crate::ValueType::Object);
        let mut view = None;
        for (position, slot) in args.iter().enumerate() {
            if slot.ty == string
                && let Some(&[literal]) = stage.string_indices(&slot.value)
            {
                return Some(Self::Text { position, literal });
            }
            // Preserve the correlation between a view and its other arguments.
            // Key by allocation site, never by a runtime object or index.
            if view.is_none()
                && slot.ty == object
                && !stage.objects.views.is_empty()
                && let &[site] = stage.sites(slot.value)
                && stage.objects.views.contains_key(&site)
            {
                view = Some(Self::View { position, site });
            }
        }
        view
    }
}

/// Bound residual code growth for a function consuming many different
/// static inputs. Overflow joins the ordinary summary, as dynamic calls do.
const MAX_VARIANTS: usize = 8;

/// What the program solve knows of each function: the frame its calls enter it with, what it
/// returns, the functions that call it, and whether it must be solved again.
#[derive(Default)]
pub struct Calls {
    fixed: Vec<(usize, Slot)>,
    pub(super) entries: Vec<Option<AbstractFrame>>,
    pub(super) returned: Vec<Slot>,
    /// What each function throws out of itself (`Solved::exits`): what a call of it throws out of its caller.
    pub(super) abrupt: Vec<Slot>,
    /// The kinds of what each function throws out of itself (`Solved::exits`), joined with `abrupt`.
    pub(super) abrupt_kinds: Vec<Caught>,
    pub(super) counts: Vec<Count>,
    /// Program-wide cells initialized on every normal exit. None until a return is reachable.
    normal: Vec<Option<Vec<Stored>>>,
    rounds: crate::dataflow::Widening<usize>,
    pub(super) callers: Vec<Vec<u32>>,
    /// What each function's calls pass past its parameters, which its `arguments` holds.
    pub(super) extras: Vec<Slot>,
    /// The call edges the body being solved decided to test (`edge_checks`), taken into its `Solved`.
    pub(super) edges: Vec<EdgeCheck>,
    pub(super) dirty: crate::bitset::BitSet,
    /// The atoms each function stores on its receiver before the receiver can reach other code
    /// (`receiver_prefix`): what a construction calling it makes every record hold as its own.
    prefix: Vec<Option<Vec<Atom>>>,
    /// Original indices name general summaries. Extra indices name versions.
    origins: Vec<u32>,
    /// Whether calls enter a version keyed by their static argument (`project`). Without it,
    /// every call of a source enters the source's one summary (`solve`).
    versioned: bool,
    versions: Vec<Vec<(Argument, u32)>>,
}

impl Calls {
    #[cold]
    fn new(functions: usize, versioned: bool) -> Self {
        Self {
            fixed: Vec::new(),
            entries: vec![None; functions],
            returned: vec![Slot::UNSET; functions],
            abrupt: vec![Slot::UNSET; functions],
            abrupt_kinds: vec![Caught::NONE; functions],
            counts: vec![Count::Pending; functions],
            normal: vec![None; functions],
            rounds: crate::dataflow::Widening::default(),
            callers: vec![Vec::new(); functions],
            extras: vec![Slot::UNSET; functions],
            edges: Vec::new(),
            dirty: crate::bitset::BitSet::new(functions),
            prefix: vec![None; functions],
            origins: (0..functions as u32).collect(),
            versioned,
            versions: vec![Vec::new(); functions],
        }
    }

    pub(super) fn source(&self, body: u32) -> u32 {
        self.origins[body as usize]
    }

    /// Direct edges need an exact script target. A forwarded argument list
    /// or a construction keeps the general summary for that function. The
    /// edge names the summary the call enters in either mode, so readers of
    /// `solved` and of the counts find the callee's facts there.
    #[cold]
    pub(super) fn resolve(
        &mut self,
        stage: &mut Abstract,
        known: &mut Option<u32>,
        callee: Slot,
        args: Option<&[Slot]>,
    ) -> Option<Effect> {
        let source = known.or_else(|| closure(stage, callee))?;
        let body = self.summary(stage, source, args);
        *known = Some(body);
        Some(Effect::Direct(body))
    }

    /// The summary a call of `source` with `args` enters: a version keyed by
    /// the static argument when versioned, else the source's own summary.
    fn summary(&mut self, stage: &mut Abstract, source: u32, args: Option<&[Slot]>) -> u32 {
        match args
            .filter(|_| self.versioned)
            .and_then(|args| Argument::of(stage, args))
        {
            Some(key) => self.target(stage, source, key),
            None => source,
        }
    }

    /// Memoize before following the edge so recursive calls see the same
    /// summary. The store remains indexed by the original lexical program.
    #[cold]
    fn target(&mut self, stage: &mut Abstract, source: u32, key: Argument) -> u32 {
        let versions = &mut self.versions[source as usize];
        if let Some(&(_, body)) = versions.iter().find(|(known, _)| *known == key) {
            return body;
        }
        if versions.len() == MAX_VARIANTS {
            return source;
        }
        let body = self.origins.len() as u32;
        versions.push((key, body));
        self.origins.push(source);
        self.entries.push(None);
        self.returned.push(Slot::UNSET);
        self.abrupt.push(Slot::UNSET);
        self.abrupt_kinds.push(Caught::NONE);
        self.counts.push(Count::Pending);
        self.normal.push(None);
        self.callers.push(Vec::new());
        self.extras.push(Slot::UNSET);
        self.dirty.grow(self.origins.len());
        stage.readers.pending.grow(self.origins.len());
        body
    }

    /// Only constructors need this proof. Decode each reached constructor
    /// once and intersect the guarantees of all its possible targets.
    #[cold]
    pub(super) fn common_fields(&mut self, set: &ProgramSet<'_>, callees: &[u32]) -> Vec<Atom> {
        let mut common = Vec::new();
        for (index, &callee) in callees.iter().enumerate() {
            let fields = self.prefix[callee as usize]
                .get_or_insert_with(|| super::abstract_prefix::receiver_prefix(set, callee));
            if index == 0 {
                common.clone_from(fields);
            } else {
                common.retain(|atom| fields.contains(atom));
            }
            if common.is_empty() {
                break;
            }
        }
        common
    }

    /// Joins `frame` into the frame function `callee` is entered with; its next solve starts there
    /// where that grew.
    #[cold]
    pub(super) fn enter(
        &mut self,
        stage: &mut Abstract,
        set: &ProgramSet<'_>,
        callee: u32,
        mut frame: AbstractFrame,
    ) {
        // Preserve incoming arguments and unknown scratch registers. Only homes
        // initialized by activation entry receive an unconditional fact.
        let function = set.record(self.source(callee));
        if function.initial_register == crate::bytecode::InitialRegister::Undefined {
            let locals = function.local_registers.iter().filter_map(|entry| {
                matches!(entry.source(function), crate::bytecode::PromotedSource::Undefined)
                    .then_some(entry.register)
            });
            for register in locals.chain(function.undefined_register) {
                if let Some(slot) = frame.slots.get_mut(register.index()) {
                    *slot = super::abstract_objects::undefined();
                }
            }
        }
        let index = callee as usize;
        let grew = match &mut self.entries[index] {
            Some(known) => known.join_round(stage, &frame, true),
            slot => {
                *slot = Some(frame);
                true
            }
        };
        if grew {
            self.dirty.insert(index);
        }
    }

    /// Joins `returned` into what function `index` returns; its callers run again where that grew.
    #[cold]
    fn returns(&mut self, stage: &mut Abstract, index: usize, solved: &mut Solved) {
        if let Ok(i) = self.fixed.binary_search_by_key(&index, |item| item.0) {
            let slot = self.fixed[i].1;
            solved.returned = slot;
            solved.exits = super::exits::Exits::of(slot, Slot::UNSET, Caught::NONE);
        }
        stage.leak([solved.returned]);
        let before = self.returned[index];
        let mut joined = before.join(stage, solved.returned);
        let count = self.counts[index].join(solved.count);
        if joined == before && count == self.counts[index] {
            return;
        }
        self.counts[index] = count;
        if joined != before && self.rounds.visit(index) {
            joined = joined.widened(before);
        }
        self.returned[index] = joined;
        self.wake_callers(index);
    }

    /// Joins what function `index` throws out of itself, its values and their kinds, into `abrupt` and `abrupt_kinds`;
    /// its callers run again where that grew.
    #[cold]
    fn throws(&mut self, stage: &mut Abstract, index: usize, exits: &Exits) {
        let before = self.abrupt[index];
        let kinds = self.abrupt_kinds[index].join(exits.kinds);
        let mut joined = before.join(stage, exits.abrupt.unwrap_or(Slot::UNSET));
        if joined == before && kinds == self.abrupt_kinds[index] {
            return;
        }
        if self.rounds.visit(index) {
            joined = joined.widened(before);
        }
        self.abrupt[index] = joined;
        self.abrupt_kinds[index] = kinds;
        self.wake_callers(index);
    }

    /// Every new path can only remove guarantees. Activation-local and
    /// captured slots can denote different instances back in the caller.
    #[cold]
    pub(super) fn normal_exit(&mut self, body: u32, frame: &AbstractFrame) {
        let index = body as usize;
        match &mut self.normal[index] {
            None => {
                self.normal[index] = Some(Stored::shared(&frame.stored).collect());
            }
            Some(cells) => {
                if !Stored::intersect(cells, &frame.stored) {
                    return;
                }
            }
        }
        self.wake_callers(index);
    }

    /// A synchronous call resumes only on a normal edge. The shared store
    /// still determines each cell's value, including writes through aliases.
    pub(super) fn resume(&self, body: u32, frame: &mut AbstractFrame) -> bool {
        let Some(cells) = &self.normal[body as usize] else {
            return false;
        };
        for &cell in Stored::unchecked_suffix(cells, &frame.stored) {
            frame.remember(cell);
        }
        true
    }

    fn wake_callers(&mut self, index: usize) {
        for &caller in &self.callers[index] {
            self.dirty.insert(caller as usize);
        }
    }

    /// The next function to solve: one whose entry grew, or whose callee's return did.
    fn next(&mut self) -> Option<usize> {
        self.dirty.pop_first()
    }
}

/// One summary per source function for consumers of whole-function facts.
/// A Direct effect names the source's summary, which holds its return facts.
#[cold]
pub fn solve(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
) -> Vec<Option<Solved>> {
    solve_set(stage, &ProgramSet::single(program, context), entry)
}

/// `solve` over the programs of `set`, solved as one closed world. Each body decodes under its own file's
/// context (`ProgramSet::context`).
#[cold]
pub fn solve_set(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    entry: (u32, AbstractFrame),
) -> Vec<Option<Solved>> {
    let calls = Calls::new(set.function_count(), false);
    propagate(stage, set, entry, calls).solved
}

/// One summary per residual body. A Direct effect names its summary, and
/// Solved::source names the rows to emit under that summary.
#[cold]
pub fn project(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
) -> Vec<Option<Solved>> {
    project_with::<super::Concrete>(stage, program, context, entry)
}

/// Provision the stage for closed reductions independently of the solve.
#[cold]
pub fn project_with<R: Reduction>(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
) -> Vec<Option<Solved>> {
    let set = ProgramSet::single(program, context);
    let calls = Calls::new(set.function_count(), true);
    let fresh = stage.sites.is_empty() && stage.bare.is_some();
    let mut initial = propagate(stage, &set, entry.clone(), calls);
    sequences::scalarize(
        stage,
        program,
        context,
        &initial.bodies,
        &mut initial.solved,
    );
    let mut solution = if fresh {
        closed::narrow::<R>(stage, program, context, entry, initial)
    } else {
        initial
    };
    scalarize::unobserved(stage, program, context, &mut solution);
    let Solution {
        mut solved, bodies, ..
    } = solution;
    views::scalarize(stage, &set, &mut solved);
    limits::resolve(program, &bodies, &mut solved);
    scalarize::time_values(stage, &set, &mut solved);
    stage.scalar_calls =
        stage.bare.is_some() && !stage.escaped() && scalarize::scalar_calls(&solved);
    if stage.scalar_calls {
        scalarize::return_windows(&mut solved);
    }
    solved
}

#[cold]
fn propagate(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    (entry, frame): (u32, AbstractFrame),
    mut calls: Calls,
) -> Solution {
    let functions = set.function_count();
    stage.bind_program(set);
    stage.enter_once(entry);
    stage.readers.pending = BitSet::new(functions);
    let mut solved: Vec<Option<Solved>> = (0..functions).map(|_| None).collect();
    calls.enter(stage, set, entry, frame);
    let bodies = solve_worklist(stage, set, &mut calls, &mut solved);
    Solution::finish(stage, calls, entry, solved, bodies)
}

#[cfg(test)]
mod dependencies;
