//! A full collection's trace of environments through the slots their readers can read.
//!
//! An environment reached from anywhere but a closure (a frame, a generator, a binding
//! reference, a module record) is read whole, with every enclosing environment, as code
//! running in it may read any of them. A closure's environment edge is instead traced
//! through `bytecode::ClosureReads`: at each distance out, only the slots the closure's code
//! and the functions nested in it can read, the slots the runtime finds by name, and the
//! lexical `this` an arrow resolves there. A closure whose table cannot say (a dynamic scope,
//! an environment past its program, a layout the table does not describe) reads its chain
//! whole. No reader reads the value of a program root's projection slot: reads of a global
//! var or module import go through it, and stores check only that it is initialized.
//!
//! Once marking ends, every slot that no edge read is cleared (`EnvironmentRuns::
//! clear_unread`): no code can read it, and its old value may be swept. An environment read
//! whole that holds no projection is marked and traced as any other cell, without an entry.

use super::{EnvironmentBindings, EnvironmentRecord, EnvironmentScope, FunctionKind, Heap, SlotUse};
use crate::bytecode::{Atom, ClosureReads};
use crate::value::Value;
use quench_stack::lazy::{Block, Lazy};
use smallvec::SmallVec;
use std::convert::Infallible;

mod edge;
use edge::EnvironmentEdge;

/// The closure reads of the programs a collection's closures run, from the VM.
pub(crate) trait ClosureReadSource {
    /// The table of the program `program` (`ProgramId::raw`) names, when it has one.
    fn closure_reads(&self, program: u32) -> Option<&ClosureReads>;
    /// The atom of the lexical `this` binding (`LEXICAL_THIS_BINDING`).
    fn lexical_this(&self) -> Atom;
    /// The function whose environments may hold root projection slots: a program's root.
    fn projection_function(&self) -> u32;
    /// Whether an environment of `function` may hold root projection slots.
    fn may_hold_projections(&self, function: u32) -> bool {
        function == self.projection_function()
    }
    /// Whether `slot` of an environment of `function` in `program` is a root projection of a
    /// global var or module import, which every read goes through
    /// (`RootSlotRule::GlobalVar`, `RootSlotRule::Import`), rather than a binding.
    fn slot_is_projection(&self, program: u32, function: u32, slot: u16) -> bool;
}

/// The `function` of a function-less environment layer: a `with` object's or a lexical
/// `this` wrapper's, which name lookups and captures pass through.
const FUNCTION_LESS_LAYER: u32 = u32::MAX;

/// A set of slot indexes, one bit each, inline for an environment of up to one word's slots.
#[derive(Debug)]
struct SlotSet {
    words: SmallVec<[u64; 1]>,
}

impl SlotSet {
    fn new(slots: usize) -> Self {
        Self {
            words: smallvec::smallvec![0; slots.div_ceil(u64::BITS as usize)],
        }
    }

    fn contains(&self, slot: usize) -> bool {
        self.words
            .get(slot / u64::BITS as usize)
            .is_some_and(|word| word & (1 << (slot % u64::BITS as usize)) != 0)
    }

    /// Adds `slot`; `false` when it was in the set (or past its slots).
    fn insert(&mut self, slot: usize) -> bool {
        let Some(word) = self.words.get_mut(slot / u64::BITS as usize) else {
            return false;
        };
        let bit = 1 << (slot % u64::BITS as usize);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

/// The slots an environment's initialization reads, made by the first such read.
struct InitializedSlots;

impl Block for InitializedSlots {
    type Source = ();
    type Ready = Box<SlotSet>;
    type Ctx<'c> = usize;
    type Error = Infallible;

    fn materialize((): &(), slots: usize) -> Result<Self::Ready, Infallible> {
        Ok(Box::new(SlotSet::new(slots)))
    }
}

/// What the edges traced so far read of an environment.
struct PartialEnvironment {
    /// Slots whose value is read.
    read: SlotSet,
    /// Slots whose initialization alone is read (`SlotUse::Initialization`): a program
    /// root's projections, which few environments hold.
    initialization: Lazy<InitializedSlots>,
    lexical_this: bool,
    /// Whether a `Whole` edge reached it.
    whole: bool,
    /// What the closure edges followed through it have cost: one for each edge and its edge
    /// to the parent, and one for each slot its demand walked (`whole_cost`).
    closure_cost: usize,
}

impl PartialEnvironment {
    fn new(slots: usize) -> Self {
        Self {
            read: SlotSet::new(slots),
            initialization: Lazy::new(()),
            lexical_this: false,
            whole: false,
            closure_cost: 0,
        }
    }

    /// What tracing an environment of `slots` whole costs, in the units of `closure_cost`:
    /// each slot, and the edge to its parent. Closure edges into one environment may cost
    /// as much again before it is traced whole, so a full collection's environment trace
    /// costs at most about twice the whole-chain trace it refines. A scope that thousands of
    /// functions close over, as a module's is, otherwise walked a demand per function
    /// (typescript-eslint, npm lane 2026-10-24: 24M slot reads over 8 full collections and
    /// a 40% slower run).
    fn whole_cost(slots: usize) -> usize {
        slots + 1
    }

    /// Records `slot` read for its initialization alone; `false` when it already was.
    fn read_initialization(&mut self, slot: usize, slots: usize) -> bool {
        let Ok(initialization) = self.initialization.demand_mut(slots);
        initialization.insert(slot)
    }

    fn use_of(&self, slot: usize) -> SlotUse {
        if self.read.contains(slot) {
            SlotUse::Value
        } else if self
            .initialization
            .peek()
            .is_some_and(|set| set.contains(slot))
        {
            SlotUse::Initialization
        } else {
            SlotUse::Unread
        }
    }
}

/// What a full collection's environment trace refines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnvironmentReads {
    /// Closure edges through their closures' reads, and program roots' projection slots.
    Closures,
    /// Program roots' projection slots alone: a closure's environment edge is an ordinary
    /// edge. A projection slot holds a copy of a global var a store left there, which no
    /// reader reads, so every full collection reads it for its initialization alone and
    /// clears its value; otherwise a dropped global's last value stayed reachable until the
    /// next full collection that refines closures.
    Projections,
}

/// One full collection's environment trace (see the module documentation). Without a
/// source, as in a minor collection, every environment is traced whole as any other cell.
pub(crate) struct EnvironmentTrace<'s> {
    source: Option<&'s dyn ClosureReadSource>,
    reads: EnvironmentReads,
    /// What the edges traced so far read of each environment they reached, in the order
    /// they reached them.
    partial: Vec<PartialEnvironment>,
    /// Each reached environment's heap slot and its position in `partial`. Sized by the
    /// environments closure edges reached, not the heap: a dense per-slot index touched a
    /// page of it for nearly every environment, at each full collection's peak.
    entries: rustc_hash::FxHashMap<u32, u32>,
    pending: Vec<EnvironmentEdge>,
    /// The closure edges followed, as (environment heap slot, program, function, distance):
    /// closures of one function made in one activation read the same slots, so each is
    /// followed once. One set for the trace, since a module environment reaches thousands
    /// of functions' edges and a per-environment list made each check linear in them.
    followed: rustc_hash::FxHashSet<(u32, u32, u32, u32)>,
    /// The last program whose table a closure edge read, which the next one most often reads.
    last_reads: Option<(u32, Option<&'s ClosureReads>)>,
}

impl<'s> EnvironmentTrace<'s> {
    /// A trace through `source` of what `reads` names.
    pub(crate) fn new(source: Option<&'s dyn ClosureReadSource>, reads: EnvironmentReads) -> Self {
        Self {
            source,
            reads,
            partial: Vec::new(),
            entries: rustc_hash::FxHashMap::default(),
            pending: Vec::new(),
            followed: rustc_hash::FxHashSet::default(),
            last_reads: None,
        }
    }

    /// The position in `partial` of the entry for heap slot `index`.
    fn entry(&self, index: u32) -> Option<usize> {
        self.entries.get(&index).map(|&entry| entry as usize)
    }

    /// Adds `partial` as the entry for heap slot `index`, at the position it returns.
    fn insert(&mut self, index: u32, partial: PartialEnvironment) -> usize {
        let position = self.partial.len();
        self.partial.push(partial);
        self.entries
            .insert(index, u32::try_from(position).expect("heap slots fit u32"));
        position
    }

    /// Whether this trace follows closure edges and the environments they reach through
    /// their reads (`closure`, `whole`). Without a source, a closure's environment edge is an
    /// ordinary edge, and an environment is marked and traced whole as any other cell.
    pub(super) fn reads_closures(&self) -> bool {
        self.source.is_some() && self.reads == EnvironmentReads::Closures
    }

    /// The function whose environments this trace takes whole edges into while closures are
    /// ordinary edges (`EnvironmentReads::Projections`), for marking that runs apart from it.
    pub(super) fn projection_function(&self) -> Option<u32> {
        self.source
            .filter(|_| self.reads == EnvironmentReads::Projections)
            .map(|source| source.projection_function())
    }

    /// A function's edge to its closure environment `environment`.
    pub(super) fn closure(
        &mut self,
        environment: Value,
        kind: &FunctionKind,
        work: &mut Vec<Value>,
    ) {
        match (self.source, kind) {
            (Some(_), FunctionKind::User(program, function))
                if self.reads == EnvironmentReads::Closures
                    && environment.direct_environment_index().is_some() =>
            {
                self.pending.push(EnvironmentEdge::Closure {
                    environment,
                    program: program.raw(),
                    function: *function,
                    distance: 1,
                });
            }
            _ => work.push(environment),
        }
    }

    /// Takes an edge that reads the environment `environment` (heap `index`, of `function`)
    /// whole, when it needs this trace: closure edges reached it first, or it may hold
    /// projections. `false` leaves it to the caller to mark and trace as any other cell.
    pub(super) fn whole(&mut self, environment: Value, index: u32, function: u32) -> bool {
        let Some(source) = self.source else {
            return false;
        };
        let traced = self.entry(index).is_some() || source.may_hold_projections(function);
        if traced {
            self.pending.push(EnvironmentEdge::Whole { environment });
        }
        traced
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn closure_reads(&mut self, program: u32) -> Option<&'s ClosureReads> {
        if let Some((cached, reads)) = self.last_reads
            && cached == program
        {
            return reads;
        }
        let reads = self.source.and_then(|source| source.closure_reads(program));
        self.last_reads = Some((program, reads));
        reads
    }
}

impl Heap {
    /// Follows the pending environment edges of `trace`, pushing the values they read onto
    /// `work`, with the environments read whole that need no entry.
    pub(super) fn trace_environment_edges(
        &mut self,
        trace: &mut EnvironmentTrace<'_>,
        work: &mut Vec<Value>,
    ) {
        while let Some(edge) = trace.pending.pop() {
            self.trace_environment_edge(trace, edge, work);
        }
    }

    /// Clears what no edge read of the environments the trace reached.
    pub(super) fn clear_unread_environment_slots(&mut self, trace: EnvironmentTrace<'_>) {
        let lexical_this = trace.source.map(|source| source.lexical_this());
        for (&index, &entry) in &trace.entries {
            let partial = &trace.partial[entry as usize];
            if !self.environment_records.is_live(index) {
                continue;
            }
            // SAFETY: live, so initialized; `&mut self` is exclusive, and clearing reads
            // writes no reference.
            let EnvironmentRecord { slots, scope, .. } =
                unsafe { self.environment_records.get_live_mut_unbarriered(index) };
            self.environment_runs.clear_unread(*slots, |slot| partial.use_of(slot));
            if partial.lexical_this {
                continue;
            }
            // A shared scope holds no dynamic bindings, so only an owned one has a `this` to clear.
            if let Some(scope) = scope.owned_id().and_then(|id| self.environment_scopes.get_mut(id)) {
                clear_lexical_this(scope, lexical_this);
            }
        }
    }
}

/// Clears the lexical `this` binding of an owned scope, whose slot no edge read.
fn clear_lexical_this(scope: &mut EnvironmentScope, lexical_this: Option<Atom>) {
    if let EnvironmentBindings::Owned(bindings) = &mut scope.dynamic_bindings {
        for (atom, value) in bindings.iter_mut() {
            if Some(*atom) == lexical_this {
                *value = Value::UNDEFINED;
            }
        }
    }
}
