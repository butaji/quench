//! Demand for the result count is separate from demand for the primary word.
use super::{Abstract, Effect, ResidualProgram, Solved};
use crate::bitset::BitSet;
use crate::staged::abstract_flow::Count;

/// If every observer folded, even a tail call can use a scalar return.
/// Otherwise restrict the proof to zero-result bodies. They have no
/// extra payload to erase and already supply nil in the primary word.
#[cold]
pub(in crate::staged::abstract_program) fn resolve(
    stage: &mut Abstract, program: &ResidualProgram, entry: usize, solved: &mut [Option<Solved>],
) {
    if stage.bare.is_none() || stage.escaped() {
        stage.scalar_calls = BitSet::EMPTY;
        return;
    }
    let n = program.function_count();
    if solved.iter().flatten().all(scalar_body) {
        stage.scalar_calls = BitSet::from_fn(n, |_| true);
        super::return_windows(solved);
        return;
    }
    let mut demand = Demand {
        direct: BitSet::new(n),
        blocked: BitSet::new(n),
        tails: Default::default(),
    };
    demand.blocked.insert(entry);
    for body in solved.iter().flatten() {
        demand.consumers(program, solved, body);
    }
    stage.scalar_calls = demand.discarded(&stage.objects.callbacks);
}

/// All call versions share their source's proof. A tail call transfers
/// the caller's count demand to the callee without inspecting the count.
struct Demand {
    direct: BitSet,
    blocked: BitSet,
    tails: std::collections::BTreeMap<usize, Vec<usize>>,
}

impl Demand {
    fn consumers(&mut self, program: &ResidualProgram, solved: &[Option<Solved>], body: &Solved) {
        let owner = body.source as usize;
        if body.count != Count::Zero {
            self.blocked.insert(owner);
        }
        let caller = program.function(owner);
        let scalar = scalar_body(body);
        for (pc, row) in body.before.iter().enumerate() {
            let Some(Effect::Direct(id)) = row.as_ref().and_then(|row| row.effect) else { continue };
            let Some(callee) = &solved[id as usize] else { continue };
            let source = callee.source as usize;
            self.direct.insert(source);
            if !scalar {
                self.blocked.insert(source);
            } else if caller.instruction_at(pc).returns_from_frame() {
                self.tails.entry(owner).or_default().push(source);
            }
        }
    }

    /// Propagate demand only from callers lacking a discard proof. Each
    /// source leaves the candidate set once, including in recursive cycles.
    fn discarded(mut self, callbacks: &BitSet) -> BitSet {
        self.direct.subtract(&self.blocked);
        self.direct.subtract(callbacks);
        let mut work: Vec<_> = self.tails.keys().copied()
            .filter(|&source| !self.direct.contains(source)).collect();
        while let Some(owner) = work.pop() {
            let Some(targets) = self.tails.get(&owner) else { continue };
            for &target in targets {
                if self.direct.contains(target) {
                    self.direct.remove(target);
                    work.push(target);
                }
            }
        }
        self.direct
    }
}

fn scalar_body(body: &Solved) -> bool {
    body.before.iter().flatten().filter_map(|row| row.effect).all(scalar_effect)
}

/// Whether an effect is scalar: its row leaves no result count for a caller to observe.
/// Every variant is named in this one match, with no wildcard arm, so a new effect
/// must state its demand here.
fn scalar_effect(effect: Effect) -> bool {
    match effect {
        // A call, or its callee, leaves the callee's result count to be consumed.
        Effect::Call(..) | Effect::Callee(..) | Effect::SuperCall(..) | Effect::PendingCall => false,
        // Each consumes or observes a second result position or an argument window.
        Effect::TakeFirst(..) | Effect::Pack(None) | Effect::Assert { .. } => false,
        // A clock or view record is held until its consumers are checked, not by its count.
        Effect::TimeRecord(..) | Effect::FreshView(..) => false,
        // A raise has no normal result, so no result count is observed.
        Effect::Abrupt(..) => true,
        // Local storage and return windows produce one word, or an alias once `return_windows` runs.
        Effect::LocalBytes { .. } | Effect::LocalElement(..) | Effect::ReturnWindow { .. } => true,
        // A time value or clock transports a single number.
        Effect::TimeValue | Effect::Clock => true,
        // A transient argument array applied to its window, or an allocation held in the abstract store.
        Effect::Pack(Some(..)) | Effect::Virtual => true,
        // Pure operations whose results are one word: constants, numbers, text and predicates.
        Effect::Constant(..) | Effect::Choice(..) | Effect::ParseNumber { .. } | Effect::NumberOr { .. } => true,
        Effect::Math { .. } | Effect::Sum(..) | Effect::Align(..) | Effect::Trips(..) => true,
        Effect::Recognize { .. } | Effect::Predicate(..) | Effect::TableIdentity | Effect::Branch(..) => true,
        Effect::Literal(..) | Effect::Input(..) | Effect::TextNumber(..) | Effect::Concatenate(..) => true,
        // Known call targets, a `super(...)` answering `this` once, and a line write.
        Effect::Direct(..) | Effect::Super(..) | Effect::SuperError(..) | Effect::Line => true,
        // Aliases and dead-zone markers, with no value window of their own.
        Effect::Alias(..) | Effect::Open(..) => true,
        // Heap reads and writes that name one value.
        Effect::EmptyRecord(..) | Effect::Environment { .. } | Effect::Field { .. } => true,
        Effect::Allocated(..) | Effect::Element { .. } => true,
    }
}
