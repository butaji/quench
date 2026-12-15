//! Reads of an environment an edge reaches: the slots the edge names, its chain, and its lexical `this`.

use super::*;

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
    pub(super) fn read_lexical_this_binding(&mut self, lexical_this: Option<Atom>, work: &mut Vec<Value>) {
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
    pub(super) fn read_edge(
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
