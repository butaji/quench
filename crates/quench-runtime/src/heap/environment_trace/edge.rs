//! The environment edges of a full collection's trace, and what each one reads of the
//! environment it reaches: the slots a closure's table names, the whole environment, a shared
//! slot's owner, or the environment's liveness alone.

use super::{ClosureReadSource, EnvironmentTrace, FUNCTION_LESS_LAYER, PartialEnvironment};
use crate::bytecode::{Atom, EnvironmentDemand};
use crate::heap::environment_scopes::scope_view_in;
use crate::heap::{
    EnvironmentBindings, EnvironmentRecord, EnvironmentRuns, EnvironmentScope, EnvironmentScopeRef,
    EnvironmentRead, EnvironmentSlotState, Heap, ScopeView, Slab,
};
use crate::value::Value;

/// What one edge into an environment needs of it.
#[derive(Clone, Copy, Debug)]
pub(super) enum EnvironmentEdge {
    /// A closure of `function` in `program` reaches the environment `distance` activations
    /// out of its own.
    Closure {
        environment: Value,
        program: u32,
        function: u32,
        distance: u32,
    },
    /// A reader of the whole scope chain reaches the environment: a frame, another cell, or
    /// a closure its table does not describe.
    Whole { environment: Value },
    /// Another environment shares `slot` with this one, which owns it.
    Slot { environment: Value, slot: u16 },
    /// Another environment shares `slot` with this one, whose initialization alone is read.
    Initialization { environment: Value, slot: u16 },
    /// Another environment shares its dynamic bindings with this one, and its lexical
    /// `this` is read.
    LexicalThis { environment: Value },
    /// The environment is named by a traced one (as a parent or a sharing owner) and must
    /// stay allocated, whether or not any of its slots is read.
    Keep { environment: Value },
}

impl EnvironmentEdge {
    fn environment(self) -> Value {
        match self {
            Self::Closure { environment, .. }
            | Self::Whole { environment }
            | Self::Slot { environment, .. }
            | Self::Initialization { environment, .. }
            | Self::LexicalThis { environment }
            | Self::Keep { environment } => environment,
        }
    }
}

/// What a closure edge reads of the environment it reaches (`closure_demand`).
enum ClosureDemand<'s> {
    /// A function-less layer, whose every slot is read.
    FunctionLess,
    /// The slots the closure's table names, in the activation the environment is.
    Table(EnvironmentDemand<'s>),
    /// The table names another activation or program, so the environment is read as an
    /// ordinary cell.
    Unmatched,
}

/// The demand a closure edge makes of an environment of `function` in `program`.
fn closure_demand<'s>(
    trace: &mut EnvironmentTrace<'s>,
    edge: EnvironmentEdge,
    function: u32,
    program: Option<u32>,
) -> Option<ClosureDemand<'s>> {
    let EnvironmentEdge::Closure {
        program: closure_program,
        function: closure,
        distance,
        ..
    } = edge
    else {
        return None;
    };
    if function == FUNCTION_LESS_LAYER {
        return Some(ClosureDemand::FunctionLess);
    }
    let reads = trace.closure_reads(closure_program);
    let demand = reads.map(|reads| reads.demand(closure, distance));
    Some(match demand {
        Some(demand @ EnvironmentDemand::Slots { owner, .. })
            if owner == function && program == Some(closure_program) =>
        {
            ClosureDemand::Table(demand)
        }
        _ => ClosureDemand::Unmatched,
    })
}

/// Whether a closure edge needs no following: its environment is traced whole already, or
/// this closure's edge was followed (`EnvironmentTrace::followed`).
fn is_redundant(trace: &mut EnvironmentTrace<'_>, edge: EnvironmentEdge, index: u32) -> bool {
    let EnvironmentEdge::Closure {
        program,
        function,
        distance,
        ..
    } = edge
    else {
        return false;
    };
    trace
        .entry(index)
        .is_some_and(|entry| trace.partial[entry].whole)
        || !trace.followed.insert((index, program, function, distance))
}

/// An environment an edge reads: its record, and what the edges traced so far read of it.
struct Reached<'r> {
    environment: Value,
    record: &'r EnvironmentRecord,
    scope: ScopeView<'r>,
    /// The environment arena, where the record's slots are (`EnvironmentRuns`).
    runs: &'r EnvironmentRuns,
    partial: &'r mut PartialEnvironment,
    pending: &'r mut Vec<EnvironmentEdge>,
    source: Option<&'r dyn ClosureReadSource>,
}

impl EnvironmentTrace<'_> {
    /// The environment an edge reads, with the partial entry at `entry`.
    fn reached<'r>(
        &'r mut self,
        environment: Value,
        record: &'r EnvironmentRecord,
        scope: ScopeView<'r>,
        runs: &'r EnvironmentRuns,
        entry: usize,
    ) -> Reached<'r> {
        Reached {
            environment,
            record,
            scope,
            runs,
            partial: &mut self.partial[entry],
            pending: &mut self.pending,
            source: self.source,
        }
    }
}

impl Reached<'_> {
    fn has_parent(&self) -> bool {
        self.record.parent.direct_environment_index().is_some()
    }

    /// Records `slot` read, tracing its value or the owner it shares the slot with the first
    /// time.
    fn read_slot(&mut self, slot: u16, work: &mut Vec<Value>) {
        if !self.partial.read.insert(usize::from(slot)) {
            return;
        }
        match self.runs.state(self.record.slots, usize::from(slot)) {
            Some(EnvironmentSlotState::Owned(value)) => work.push(value),
            Some(EnvironmentSlotState::Shared(owner)) => {
                self.pending.push(EnvironmentEdge::Slot {
                    environment: owner,
                    slot,
                });
            }
            None => {}
        }
    }

    /// Records `slot` read for its initialization alone, which a shared slot reads from its
    /// owner.
    fn read_initialization(&mut self, slot: u16) {
        if self
            .partial
            .read_initialization(usize::from(slot), self.runs.len(self.record.slots))
            && let Some(EnvironmentSlotState::Shared(owner)) =
                self.runs.state(self.record.slots, usize::from(slot))
        {
            self.pending.push(EnvironmentEdge::Initialization {
                environment: owner,
                slot,
            });
        }
    }

    fn read_all(&mut self, work: &mut Vec<Value>) {
        for slot in (0..self.runs.len(self.record.slots)).filter_map(|slot| u16::try_from(slot).ok()) {
            self.read_slot(slot, work);
        }
    }

    /// Reads a closure edge's slots, then passes the edge on to the parent; `None` when the
    /// edge's cost reads the environment whole instead.
    fn read_closure(
        &mut self,
        program: u32,
        closure: u32,
        distance: u32,
        demand: Option<ClosureDemand<'_>>,
        work: &mut Vec<Value>,
    ) -> Option<bool> {
        let slots = self.runs.len(self.record.slots);
        let walked = match &demand {
            Some(ClosureDemand::Table(demand @ EnvironmentDemand::Slots { .. })) => {
                demand.slot_count()
            }
            _ => slots,
        };
        self.partial.closure_cost += 1 + walked;
        if self.partial.closure_cost > PartialEnvironment::whole_cost(slots) {
            self.pending.push(EnvironmentEdge::Whole {
                environment: self.environment,
            });
            return None;
        }
        let (lexical_this, next_distance) = self.read_demanded(demand, distance, work);
        if self.has_parent() {
            self.pending.push(EnvironmentEdge::Closure {
                environment: self.record.parent,
                program,
                function: closure,
                distance: next_distance,
            });
        }
        Some(lexical_this)
    }

    /// Reads the slots a closure's demand names, or every slot of a function-less layer. The
    /// result is the distance the edge passes on, and whether the lexical `this` is read.
    fn read_demanded(
        &mut self,
        demand: Option<ClosureDemand<'_>>,
        distance: u32,
        work: &mut Vec<Value>,
    ) -> (bool, u32) {
        match demand {
            Some(ClosureDemand::Table(demand @ EnvironmentDemand::Slots { lexical_this, .. })) => {
                for slot in demand.slot_iter() {
                    self.read_slot(slot, work);
                }
                (lexical_this, distance + 1)
            }
            _ => {
                self.read_all(work);
                (true, distance)
            }
        }
    }

    /// Reads the environment whole, once. A per-iteration copy reads the slots it lists, and
    /// its default owner whole: one edge there, rather than one per unlisted slot, reads every
    /// copy of one owner in the owner's slots, at most adding the slots the copies list
    /// (playwright, npm lane 2026-10-27: 198K binary searches and as many slot edges, 6% of
    /// the run).
    fn read_whole(&mut self, work: &mut Vec<Value>) -> Option<bool> {
        if std::mem::replace(&mut self.partial.whole, true) {
            return None;
        }
        let source = self.source.expect("edges are traced only with a source");
        let record = self.record;
        let program = self.scope.program();
        let runs = self.runs;
        match runs.default_owner(record.slots) {
            Some(owner) => {
                for slot in runs
                    .sparse_indexes(record.slots)
                    .filter_map(|slot| u16::try_from(slot).ok())
                {
                    self.read_whole_slot(source, program, slot, work);
                }
                self.pending
                    .push(EnvironmentEdge::Whole { environment: owner });
            }
            None => {
                for slot in (0..runs.len(record.slots)).filter_map(|slot| u16::try_from(slot).ok()) {
                    self.read_whole_slot(source, program, slot, work);
                }
            }
        }
        if self.has_parent() {
            work.push(record.parent);
        }
        Some(true)
    }

    /// Reads one slot of a whole environment. A projection's reads go through it, and its
    /// stores check only that it is initialized.
    fn read_whole_slot(
        &mut self,
        source: &dyn ClosureReadSource,
        program: Option<u32>,
        slot: u16,
        work: &mut Vec<Value>,
    ) {
        let function = self.record.function;
        if program.is_some_and(|program| source.slot_is_projection(program, function, slot)) {
            self.read_initialization(slot);
        } else {
            self.read_slot(slot, work);
        }
    }

    /// Reads the lexical `this` binding of the environment's dynamic bindings, once.
    fn read_lexical_this_binding(&mut self, lexical_this: Option<Atom>, work: &mut Vec<Value>) {
        if std::mem::replace(&mut self.partial.lexical_this, true) {
            return;
        }
        match self.scope.dynamic_bindings() {
            EnvironmentBindings::Owned(bindings) => work.extend(
                bindings
                    .iter()
                    .filter(|(atom, _)| Some(*atom) == lexical_this)
                    .map(|(_, value)| *value),
            ),
            EnvironmentBindings::Shared(owner) => {
                self.pending.push(EnvironmentEdge::LexicalThis {
                    environment: *owner,
                });
            }
        }
    }

    /// Reads the environment as `edge` asks. `None` ends the edge's trace here; otherwise the
    /// result says whether the lexical `this` binding is read too.
    fn read_edge(
        &mut self,
        edge: EnvironmentEdge,
        demand: Option<ClosureDemand<'_>>,
        work: &mut Vec<Value>,
    ) -> Option<bool> {
        match edge {
            EnvironmentEdge::Closure {
                program,
                function: closure,
                distance,
                ..
            } => self.read_closure(program, closure, distance, demand, work),
            EnvironmentEdge::Whole { .. } => self.read_whole(work),
            EnvironmentEdge::Slot { slot, .. } => {
                self.read_slot(slot, work);
                Some(false)
            }
            EnvironmentEdge::Initialization { slot, .. } => {
                self.read_initialization(slot);
                Some(false)
            }
            EnvironmentEdge::LexicalThis { .. } => Some(true),
            EnvironmentEdge::Keep { .. } => Some(false),
        }
    }
}

impl Heap {
    /// Follows one edge: reads the environment it names as the edge asks, and enters the
    /// environment on its first reach.
    pub(super) fn trace_environment_edge(
        &mut self,
        trace: &mut EnvironmentTrace<'_>,
        edge: EnvironmentEdge,
        work: &mut Vec<Value>,
    ) {
        let environment = edge.environment();
        let Some(index) = self.live_environment_index(environment) else {
            work.push(environment);
            return;
        };
        let record = self.live_record(index);
        let scope = self.live_scope(record.scope);
        let runs = self.live_runs();
        if is_redundant(trace, edge, index) {
            return;
        }
        // A closure edge resolves against the environment's layout: the slots its table names
        // when the environment is the activation the table expects there, its chain whole
        // otherwise. A function-less layer passes the edge on, as captures pass it.
        let demand = closure_demand(trace, edge, record.function, scope.program());
        if matches!(demand, Some(ClosureDemand::Unmatched)) {
            work.push(environment);
            return;
        }
        let lexical_this = trace.source.map(|source| source.lexical_this());
        let Some(entry) = trace
            .entry(index)
            .or_else(|| self.enter_environment(trace, edge, index, record, scope, runs, lexical_this, work))
        else {
            return;
        };
        let mut reached = trace.reached(environment, record, scope, runs, entry);
        let Some(read_lexical_this) = reached.read_edge(edge, demand, work) else {
            return;
        };
        if read_lexical_this {
            reached.read_lexical_this_binding(lexical_this, work);
        }
    }

    fn live_environment_index(&self, environment: Value) -> Option<u32> {
        environment
            .direct_environment_index()
            .filter(|&index| self.environment_records.is_live(index))
    }

    /// The record of a live environment. Records never move while they live, and marking
    /// writes only the space's mark words, apart from the record.
    fn live_record<'r>(&self, index: u32) -> &'r EnvironmentRecord {
        // SAFETY: live, so initialized; as above, the record stays where it is.
        unsafe { &*std::ptr::from_ref(self.environment_records.get_live(index)) }
    }

    /// The scope a live record names, as a view that outlives the borrow of `self`.
    fn live_scope<'r>(&self, scope: EnvironmentScopeRef) -> ScopeView<'r> {
        // SAFETY: a trace inserts no scope, so the slab's slots stay where they are while the
        // environments it reads are live, as their records do.
        let scopes: &'r Slab<EnvironmentScope> =
            unsafe { &*std::ptr::from_ref(&self.environment_scopes) };
        scope_view_in(scopes, scope)
    }

    /// The environment arena of the trace, which marking reads and never writes.
    fn live_runs<'r>(&self) -> &'r EnvironmentRuns {
        // SAFETY: the arena stays where it is while marking runs, and marking writes no slot.
        unsafe { &*std::ptr::from_ref(&self.environment_runs) }
    }

    /// Marks an environment that an edge reaches first, keeps what it names alive, and gives
    /// its dynamic bindings and with-objects to the work list. `None` when it was marked
    /// already, so traced whole with no entry.
    fn enter_environment(
        &mut self,
        trace: &mut EnvironmentTrace<'_>,
        edge: EnvironmentEdge,
        index: u32,
        record: &EnvironmentRecord,
        scope: ScopeView<'_>,
        runs: &EnvironmentRuns,
        lexical_this: Option<Atom>,
        work: &mut Vec<Value>,
    ) -> Option<usize> {
        if !self.environment_records.mark_if_new(index) {
            return None;
        }
        let records = &self.environment_records;
        let unmarked = |value: Value| {
            value
                .direct_environment_index()
                .is_some_and(|index| !records.is_marked(index))
        };
        keep_named_environments(trace, edge, record, runs, &unmarked);
        give_dynamic_bindings(trace, scope, lexical_this, &unmarked, work);
        work.extend(scope.with_objects().iter().copied());
        Some(trace.insert(index, PartialEnvironment::new(runs.len(record.slots))))
    }
}

/// What every traced environment keeps whatever its readers: the environments it names stay
/// allocated, as `Keep` edges. Closure and whole edges go on to the parent, so they keep the
/// parent for it.
fn keep_named_environments(
    trace: &mut EnvironmentTrace<'_>,
    edge: EnvironmentEdge,
    record: &EnvironmentRecord,
    runs: &EnvironmentRuns,
    unmarked: &impl Fn(Value) -> bool,
) {
    if !matches!(
        edge,
        EnvironmentEdge::Closure { .. } | EnvironmentEdge::Whole { .. }
    ) && unmarked(record.parent)
    {
        trace.pending.push(EnvironmentEdge::Keep {
            environment: record.parent,
        });
    }
    if let Some(owner) = runs
        .default_owner(record.slots)
        .filter(|owner| unmarked(*owner))
    {
        trace
            .pending
            .push(EnvironmentEdge::Keep { environment: owner });
    }
}

/// Gives an environment's dynamic bindings on: those other than the lexical `this` go to the
/// work list, and a shared owner of them is kept.
fn give_dynamic_bindings(
    trace: &mut EnvironmentTrace<'_>,
    scope: ScopeView<'_>,
    lexical_this: Option<Atom>,
    unmarked: &impl Fn(Value) -> bool,
    work: &mut Vec<Value>,
) {
    match scope.dynamic_bindings() {
        EnvironmentBindings::Owned(bindings) => work.extend(
            bindings
                .iter()
                .filter(|(atom, _)| Some(*atom) != lexical_this)
                .map(|(_, value)| *value),
        ),
        EnvironmentBindings::Shared(owner) => {
            if unmarked(*owner) {
                trace.pending.push(EnvironmentEdge::Keep {
                    environment: *owner,
                });
            }
        }
    }
}
