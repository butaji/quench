//! The abstract solve of a closed program: each reached function solved by its rows
//! (`abstract_flow`) from the join of the frames its calls enter it with, each call defining its
//! result as the join of what its callees return, to the program's fixpoint. A callee is what the
//! call's callee word names: the closures its allocation sites make, or the function the record
//! names. Closed projection separates calls by a proven static argument. The
//! context-insensitive view joins the same transfers into one summary per source.

mod module_cells;
mod scalarize;

use super::DecodeContext;
use super::abstract_bindings::Stored;
use super::abstract_calls::{Passed, entered};
use super::abstract_flow::{Body, Count, Solved};
use super::abstract_frame::{AbstractFrame, Effect, Slot};
use super::abstract_modules::{ExportedCell, ModuleSeed};
use super::abstract_stage::Abstract;
use crate::bitset::BitSet;
use crate::bytecode::ResidualProgram;
use std::collections::HashMap;

pub use module_cells::project_exporting;
use module_cells::{exported_cells, release_exports};

use crate::typed_ir::Type;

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
            _ => None,
        });
    let first = functions.next()??;
    functions
        .all(|function| function == Some(first))
        .then_some(first)
}

/// One literal argument partitions a function's incoming frames. Choosing
/// one position avoids a Cartesian product, even on recursive paths.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Argument {
    position: usize,
    literal: u32,
}

impl Argument {
    #[cold]
    fn of(stage: &Abstract, args: &[Slot]) -> Option<Self> {
        let string = Type::language(crate::ValueType::String);
        args.iter().enumerate().find_map(|(position, slot)| {
            if slot.ty != string {
                return None;
            }
            let &[literal] = stage.string_indices(&slot.value)? else {
                return None;
            };
            Some(Self { position, literal })
        })
    }
}

/// Bound residual code growth for a function consuming many different
/// strings. Overflow joins the ordinary summary, as dynamic calls do.
const MAX_VARIANTS: usize = 8;

/// Track a whole site as one dependency. An unknown key can alias every
/// field, and a named read can observe an earlier unknown-key write.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Location {
    Activation(u32),
    Object(super::abstract_stage::Site),
    Binding(super::abstract_bindings::Binding),
}

/// Each read subscribes the current solve, even when the cell is still
/// empty. Growth consumes the subscription. The next solve renews it
/// only if the read remains reachable.
#[derive(Default)]
pub(super) struct Readers {
    current: Option<usize>,
    by_location: HashMap<Location, BitSet>,
    pending: BitSet,
}

impl Abstract {
    pub(super) fn watch(&mut self, location: Location) {
        if let Some(index) = self.readers.current {
            self.readers
                .by_location
                .entry(location)
                .or_default()
                .insert_growing(index);
        }
    }

    pub(super) fn changed(&mut self, location: Location) {
        if self.readers.current.is_none() {
            self.mark_grown();
        } else if let Some(readers) = self.readers.by_location.remove(&location) {
            self.readers.pending.union_with(&readers);
        }
    }

    /// Escape, re-entry and raw heap writes still invalidate all summaries.
    fn schedule(&mut self, dirty: &mut BitSet, solved: &[Option<Solved>]) {
        dirty.union_with(&self.readers.pending);
        self.readers.pending.clear();
        if self.grew() {
            for (index, done) in solved.iter().enumerate() {
                if done.is_some() {
                    dirty.insert(index);
                }
            }
        }
    }
}

/// What the program solve knows of each function: the frame its calls enter it with, what it
/// returns, the functions that call it, and whether it must be solved again.
#[derive(Default)]
pub struct Calls {
    pub(super) entries: Vec<Option<AbstractFrame>>,
    pub(super) returned: Vec<Slot>,
    /// What each function throws out of itself (`Solved::exits`): what a call of it throws out of its caller.
    pub(super) abrupt: Vec<Slot>,
    pub(super) counts: Vec<Count>,
    /// Program-wide cells initialized on every normal exit. None until a return is reachable.
    normal: Vec<Option<Vec<Stored>>>,
    rounds: crate::dataflow::Widening<usize>,
    pub(super) callers: Vec<Vec<u32>>,
    /// What each function's calls pass past its parameters, which its `arguments` holds.
    pub(super) extras: Vec<Slot>,
    pub(super) dirty: crate::bitset::BitSet,
    /// The atoms each function stores on its receiver before the receiver can reach other code
    /// (`receiver_prefix`): what a construction calling it makes every record hold as its own.
    prefix: Vec<Option<Vec<u32>>>,
    /// Original indices name general summaries. Extra indices name versions.
    origins: Vec<u32>,
    /// Whether calls enter a version keyed by their literal argument (`project`). Without it,
    /// every call of a source enters the source's one summary (`solve`).
    versioned: bool,
    versions: Vec<Vec<(Argument, u32)>>,
}

impl Calls {
    #[cold]
    fn new(functions: usize, versioned: bool) -> Self {
        Self {
            entries: vec![None; functions],
            returned: vec![Slot::UNSET; functions],
            abrupt: vec![Slot::UNSET; functions],
            counts: vec![Count::Pending; functions],
            normal: vec![None; functions],
            rounds: crate::dataflow::Widening::default(),
            callers: vec![Vec::new(); functions],
            extras: vec![Slot::UNSET; functions],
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
    /// the literal argument when versioned, else the source's own summary.
    fn summary(&mut self, stage: &mut Abstract, source: u32, args: Option<&[Slot]>) -> u32 {
        match args.filter(|_| self.versioned).and_then(|args| Argument::of(stage, args)) {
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
    pub(super) fn common_fields(
        &mut self,
        program: &ResidualProgram,
        context: DecodeContext<'_>,
        callees: &[u32],
    ) -> Vec<u32> {
        let mut common = Vec::new();
        for (index, &callee) in callees.iter().enumerate() {
            let fields = self.prefix[callee as usize]
                .get_or_insert_with(|| super::abstract_prefix::receiver_prefix(program, callee as usize, context));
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
        program: &ResidualProgram,
        callee: u32,
        mut frame: AbstractFrame,
    ) {
        // Frame entry initializes the reserved plain-call receiver even in a
        // reused register file. Other scratch registers can still be stale.
        let function = program.function(self.source(callee) as usize);
        if function.initial_register == crate::bytecode::InitialRegister::Undefined
            && let Some(register) = function.undefined_register
            && let Some(slot) = frame.slots.get_mut(usize::from(register))
        {
            *slot = super::abstract_objects::undefined();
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
    fn returns(&mut self, stage: &mut Abstract, index: usize, solved: &Solved) {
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

    /// Joins what function `index` throws out of itself into `abrupt`; its callers run again where that grew.
    #[cold]
    fn throws(&mut self, stage: &mut Abstract, index: usize, thrown: Option<Slot>) {
        let before = self.abrupt[index];
        let mut joined = before.join(stage, thrown.unwrap_or(Slot::UNSET));
        if joined == before {
            return;
        }
        if self.rounds.visit(index) {
            joined = joined.widened(before);
        }
        self.abrupt[index] = joined;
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
                let before = cells.len();
                cells.retain(|cell| frame.stored.contains(cell));
                if cells.len() == before {
                    return;
                }
            }
        }
        self.wake_callers(index);
    }

    /// A synchronous call resumes only on a normal edge. The shared store
    /// still determines each cell's value, including writes through aliases.
    pub(super) fn resume(&self, body: u32, frame: &mut AbstractFrame) -> bool {
        let Some(cells) = &self.normal[body as usize] else { return false };
        for &cell in cells {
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
    let calls = Calls::new(program.functions.len(), false);
    propagate(stage, program, context, entry, calls, &[], &[]).0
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
    project_seeded(stage, program, context, entry, &[])
}

/// `project`, with the entry body's module environment starting as `seeds` says (`ModuleSeed`).
#[cold]
pub fn project_seeded(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
    seeds: &[ModuleSeed],
) -> Vec<Option<Solved>> {
    project_exporting(stage, program, context, entry, seeds, &[]).0
}

/// A direct call only transfers the primary result to its destination.
/// Tail forwarding cannot expose the count unless some reachable observer
/// consumes it. Keep the effect match exhaustive so new host rows have to
/// state their demand. Unresolved calls include pack and spread helpers.
#[cold]
fn scalar_calls(solved: &[Option<Solved>]) -> bool {
    solved.iter().flatten().flat_map(|body| body.before.iter().flatten())
        .filter_map(|row| row.effect)
        .all(|effect| match effect {
            Effect::Abrupt | Effect::TimeRecord(_) | Effect::Callee(_) | Effect::Call(..) | Effect::Pack(None) => false,
            Effect::ReturnWindow { .. } | Effect::TimeValue | Effect::Clock | Effect::Pack(Some(_)) | Effect::Virtual => true,
            Effect::Direct(_) | Effect::Line | Effect::Alias(_) | Effect::Constant(_) | Effect::Choice(_) | Effect::Recognize { .. }
            | Effect::Branch(_) | Effect::Literal(_) | Effect::Input(_) | Effect::TextNumber(_)
            | Effect::Concatenate(_) | Effect::EmptyRecord(_) | Effect::Open(_)
            | Effect::Environment { .. } | Effect::Field { .. } | Effect::Allocated(_) | Effect::Element { .. } => true,
        })
}

#[cold]
fn propagate(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    (entry, mut frame): (u32, AbstractFrame),
    mut calls: Calls,
    seeds: &[ModuleSeed],
    exports: &[u16],
) -> (Vec<Option<Solved>>, Vec<ExportedCell>) {
    let functions = program.functions.len();
    let module = entry;
    stage.bind_program(program);
    stage.enter_once(entry);
    seed_entry(stage, &mut frame, entry, seeds);
    stage.readers.pending = BitSet::new(functions);
    let mut bodies: Vec<_> = (0..functions).map(|_| None).collect();
    let mut solved: Vec<Option<Solved>> = (0..functions).map(|_| None).collect();
    calls.enter(stage, program, entry, frame);
    while let Some(index) = calls.next() {
        let Some(entry) = calls.entries[index].clone() else {
            continue;
        };
        stage.readers.current = Some(index);
        let source = calls.source(index as u32);
        let body = bodies[source as usize].get_or_insert_with(|| {
            stage.prepare_scope(program, source as usize);
            let function = program.function(source as usize);
            Box::new(Body::new(function, context, function.instructions().collect()))
        });
        let function = body.solve(
            stage,
            context,
            (source, entry),
            Some((program, index as u32, &mut calls)),
        );
        calls.returns(stage, index, &function);
        calls.throws(stage, index, function.exits.abrupt);
        solved.resize_with(calls.entries.len(), || None);
        solved[index] = Some(function);
        release_exports(stage, module, exports);
        enter_released(stage, program, &mut calls);
        stage.schedule(&mut calls.dirty, &solved);
    }
    stage.readers = Readers::default();
    let cells = exported_cells(stage, module, exports, calls.exit_stores(module));
    (solved, cells)
}

/// Binds each seed of the entry body's module environment, and marks the slots it initialized in `frame`.
fn seed_entry(stage: &mut Abstract, frame: &mut AbstractFrame, entry: u32, seeds: &[ModuleSeed]) {
    for seed in seeds {
        let binding = stage.seed_slot(entry, seed.slot, seed.value);
        if seed.stored {
            frame.remember(Stored::Binding(binding));
        }
    }
}

/// A function whose closure was released may be called by anything with anything.
#[cold]
fn enter_released(stage: &mut Abstract, program: &ResidualProgram, calls: &mut Calls) {
    let anything = Passed {
        listed: Vec::new(),
        rest: Slot::ANY,
    };
    for released in stage.take_released() {
        stage.observe_call(released, None);
        let mut any = entered(stage, program, (Slot::ANY, &anything), released);
        stage.callback_entry(released, &mut any);
        calls.enter(stage, program, released, any);
        calls.pass_extras(stage, program, released, &anything);
    }
}
