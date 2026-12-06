//! A function's solve as a table lookup across rounds (`kinds::analyze_bodies`): a solve is a pure function of what
//! it reads, so where none of that changed since the function's last solve, its kinds and calls are that solve's.
//!
//! What a solve reads, each kept as an epoch that rises when it changes:
//! - its parameters, `this` and argument count: past a solve only a call's entry and the reset of an uncalled function change a
//!   function's kinds, and only those two (`kinds::enter`, `kinds::reset_uncalled`), so where they hold the kinds
//!   are still the last solve's;
//! - the signature (whether it is reached, what it returns and throws) of each function it calls, which its calls
//!   read: the callees are those of the calls it saw;
//! - the heap's facts other than the environments, the classes' fields, the array literals' elements and pushed values,
//!   and the settled flag (`shared`);
//! - what it read of the rest (`Reads`, which the readers note as the solve runs): the parts of each class (`ClassPart`:
//!   a field, or the layout), since a counter field climbing its widening steps changes one field a round, which only
//!   the functions reading that field read; the elements and pushed values of each array literal, by site, for the same reason; the
//!   settled flag, which only a read of an absent field asks; and late widening, which only a join that widens asks;
//! - its own environment, which its locals read where its closures share it, and the slot of each environment out
//!   from it that one of its captures reads (`heap::scopes`);
//! - the maker of each function whose maker it read (`Facts::parent`), and whether each environment it asked of is a
//!   shared record (`Facts::is_boxed`): a closure's maker and a record are learned one function at a time.
//!
//! The facts a solve writes are joins, so a lookup that skips them rejoins nothing the heap does not hold already.
use quench_runtime::bitset::BitSet;
use super::heap::Facts;
use super::kinds::{Argc, Call, FunctionKinds, Val};

/// One function's last solve: the parameters and `this` it read, the calls it saw, and the epochs of what it read.
struct Solved {
    entry: (Vec<Val>, Val, Argc, bool),
    calls: Vec<Call>,
    signatures: Vec<(u32, u64)>,
    shared: u64,
    env: Vec<(Slot, u64)>,
    classes: Vec<(ClassPart, u64)>,
    arrays: Vec<((u32, u32), u64)>,
    parents: Vec<(u32, u64)>,
    boxed: Vec<(u32, u64)>,
    /// The epochs of the settled flag and of late widening, where the solve read them.
    settled: Option<u64>,
    late: Option<u64>,
}

/// A part of a class a solve reads: its layout, the atoms of its fields in order (`LAYOUT`), or its field at index `i`
/// (`i + 1`).
pub(super) type ClassPart = (u32, u32);
pub(super) const LAYOUT: u32 = 0;

/// What the solve under way read of the facts that change part by part (`Solved`), noted by their readers.
#[derive(Default)]
pub(super) struct Reads {
    classes: Vec<ClassPart>,
    arrays: Vec<(u32, u32)>,
    parents: Vec<u32>,
    boxed: Vec<u32>,
    pub(super) settled: bool,
    pub(super) widened: bool,
}

impl Reads {
    pub(super) fn class(&mut self, part: ClassPart) {
        if !self.classes.contains(&part) {
            self.classes.push(part);
        }
    }

    pub(super) fn array(&mut self, site: (u32, u32)) {
        if !self.arrays.contains(&site) {
            self.arrays.push(site);
        }
    }

    pub(super) fn parent(&mut self, function: u32) {
        if !self.parents.contains(&function) {
            self.parents.push(function);
        }
    }

    pub(super) fn boxed(&mut self, function: u32) {
        if !self.boxed.contains(&function) {
            self.boxed.push(function);
        }
    }
}

std::thread_local! {
    /// What the solve under way read (`note`, `take_reads`).
    static READS: std::cell::RefCell<Reads> = std::cell::RefCell::new(Reads::default());
}

/// Notes a read of the solve under way.
pub(super) fn note(read: impl FnOnce(&mut Reads)) {
    READS.with(|reads| read(&mut reads.borrow_mut()));
}

/// What was read since the last call, which starts a new log.
pub(super) fn take_reads() -> Reads {
    READS.with(|reads| std::mem::take(&mut *reads.borrow_mut()))
}

/// An environment a solve reads: a function's, whole (`None`), or one slot of it.
type Slot = (u32, Option<u16>);

/// The last solve of each function and the epochs of what solves read.
#[derive(Default)]
pub(super) struct Reuse {
    solved: Vec<Option<Solved>>,
    signatures: Vec<u64>,
    shared: u64,
    env: Vec<u64>,
    slots: Vec<Vec<u64>>,
    /// Each class's epochs by part (`ClassPart`).
    classes: Vec<Vec<u64>>,
    arrays: Vec<((u32, u32), u64)>,
    /// Each function's epochs of its maker and of whether its environment is a shared record.
    parents: Vec<u64>,
    boxed: Vec<u64>,
    settled: u64,
    late: u64,
    seen: Option<(Facts, bool)>,
}

/// What a caller reads of a function: whether it is reached, what it returns and what it throws.
type Signature = Option<(Val, Val)>;

/// Each function's signature.
pub(super) fn signatures(functions: &[Option<FunctionKinds>]) -> Vec<Signature> {
    functions
        .iter()
        .map(|kinds| {
            kinds
                .as_ref()
                .map(|kinds| (kinds.returns.clone(), kinds.throws.clone()))
        })
        .collect()
}

impl Reuse {
    /// Starts a round over `facts`, with late widening `late`: raises the epoch of each part that changed since
    /// the last round.
    pub(super) fn observe(&mut self, facts: &Facts, late: bool) {
        if self.env.len() < facts.env.len() {
            self.env.resize(facts.env.len(), 0);
            self.slots.resize(facts.env.len(), Vec::new());
        }
        let mut now = facts.clone();
        if let Some((mut seen, was_late)) = self.seen.take() {
            for (at, locals) in now.env.iter().enumerate() {
                let old = seen.env.get(at).map_or(&[][..], Vec::as_slice);
                if old != locals.as_slice() {
                    self.env[at] += 1;
                    bump_each(&mut self.slots[at], old, locals);
                }
            }
            bump_classes(&mut self.classes, &seen.classes, &now.classes);
            self.bump_arrays(&seen.arrays, &now.arrays);
            self.bump_arrays(&seen.grown, &now.grown);
            bump_each(&mut self.parents, &seen.parents, &now.parents);
            bump_bits(&mut self.boxed, &seen.boxed, &now.boxed);
            self.settled += u64::from(seen.settled != now.settled);
            self.late += u64::from(was_late != late);
            self.shared += u64::from(shared_changed(&mut seen, &mut now));
        }
        self.seen = Some((now, late));
    }

    /// Records that the signature of `function` changed (`signatures`).
    pub(super) fn signature_changed(&mut self, function: usize) {
        if self.signatures.len() <= function {
            self.signatures.resize(function + 1, 0);
        }
        self.signatures[function] += 1;
    }

    /// The epoch of the signature of `function`.
    fn signature(&self, function: u32) -> u64 {
        self.signatures.get(function as usize).copied().unwrap_or(0)
    }

    /// The last solve of `function`, where nothing it read changed since: its kinds hold `current`.
    pub(super) fn hit(&self, function: usize, current: &FunctionKinds) -> Option<&[Call]> {
        let solved = self.solved.get(function)?.as_ref()?;
        let fresh = solved
            .signatures
            .iter()
            .all(|(at, epoch)| self.signature(*at) == *epoch)
            && solved.shared == self.shared
            && solved
                .env
                .iter()
                .all(|(slot, epoch)| self.epoch(*slot) == *epoch)
            && solved
                .classes
                .iter()
                .all(|(part, epoch)| self.class_epoch(*part) == *epoch)
            && solved
                .arrays
                .iter()
                .all(|(site, epoch)| self.array_epoch(*site) == *epoch)
            && solved
                .parents
                .iter()
                .all(|(at, epoch)| epoch_of(&self.parents, *at) == *epoch)
            && solved
                .boxed
                .iter()
                .all(|(at, epoch)| epoch_of(&self.boxed, *at) == *epoch)
            && solved.settled.is_none_or(|epoch| epoch == self.settled)
            && solved.late.is_none_or(|epoch| epoch == self.late);
        (fresh
            && (
                &solved.entry.0,
                &solved.entry.1,
                &solved.entry.2,
                solved.entry.3,
            ) == (&current.params, &current.this, &current.argc, current.plain))
            .then_some(solved.calls.as_slice())
    }

    /// The epoch of the elements of the array literal at `site`.
    fn array_epoch(&self, site: (u32, u32)) -> u64 {
        self.arrays
            .iter()
            .find(|(at, _)| *at == site)
            .map_or(0, |(_, epoch)| *epoch)
    }

    /// Raises the epoch of each array literal whose elements (or pushed values) differ between `old` and `new`, by site.
    fn bump_arrays<T: PartialEq>(&mut self, old: &[((u32, u32), T)], new: &[((u32, u32), T)]) {
        fn elements<T>(list: &[((u32, u32), T)], site: (u32, u32)) -> Option<&T> {
            list.iter()
                .find(|(at, _)| *at == site)
                .map(|(_, values)| values)
        }
        for (site, _) in old.iter().chain(new) {
            if elements(old, *site) != elements(new, *site) {
                match self.arrays.iter_mut().find(|(at, _)| at == site) {
                    Some((_, epoch)) => *epoch += 1,
                    None => self.arrays.push((*site, 1)),
                }
            }
        }
    }

    /// The epoch of `part` of its class.
    fn class_epoch(&self, (class, part): ClassPart) -> u64 {
        self.classes
            .get(class as usize)
            .and_then(|parts| parts.get(part as usize))
            .copied()
            .unwrap_or(0)
    }

    /// The epoch of the environment `slot` names.
    fn epoch(&self, (function, slot): Slot) -> u64 {
        let at = function as usize;
        match slot {
            None => self.env.get(at).copied().unwrap_or(0),
            Some(slot) => self
                .slots
                .get(at)
                .and_then(|slots| slots.get(usize::from(slot)))
                .copied()
                .unwrap_or(0),
        }
    }

    /// Keeps the solve of `function` over `facts`, whose code has `captures` (`heap::captures`): the parameters and
    /// `this` of its `output` and the `calls` it saw.
    pub(super) fn keep(
        &mut self,
        function: usize,
        (facts, captures): (&Facts, &[(u16, u16)]),
        output: &FunctionKinds,
        (calls, reads): (Vec<Call>, Reads),
    ) {
        if self.solved.len() <= function {
            self.solved.resize_with(function + 1, || None);
        }
        let mut callees: Vec<u32> = calls.iter().map(|call| call.0).collect();
        callees.sort_unstable();
        callees.dedup();
        self.solved[function] = Some(Solved {
            entry: (
                output.params.clone(),
                output.this.clone(),
                output.argc,
                output.plain,
            ),
            calls,
            signatures: stamped(callees, |at| self.signature(at)),
            shared: self.shared,
            env: stamped(read_slots(facts, function as u32, captures), |slot| {
                self.epoch(slot)
            }),
            classes: stamped(reads.classes, |part| self.class_epoch(part)),
            arrays: stamped(reads.arrays, |site| self.array_epoch(site)),
            parents: stamped(reads.parents, |at| epoch_of(&self.parents, at)),
            boxed: stamped(reads.boxed, |at| epoch_of(&self.boxed, at)),
            settled: reads.settled.then_some(self.settled),
            late: reads.widened.then_some(self.late),
        });
    }
}

/// Each of `keys` with its epoch now.
fn stamped<K: Copy>(keys: Vec<K>, epoch: impl Fn(K) -> u64) -> Vec<(K, u64)> {
    keys.into_iter().map(|key| (key, epoch(key))).collect()
}

/// The environments a solve of `function` reads: its own, whole, and for each of its `captures` the slot of the
/// frame `depth` out (`heap::scopes`, as `heap::capture` reads it).
fn read_slots(facts: &Facts, function: u32, captures: &[(u16, u16)]) -> Vec<Slot> {
    let mut slots = vec![(function, None)];
    for (depth, slot) in captures {
        if let Some(frame) = super::heap::scopes(facts, function, *depth).last() {
            slots.push((*frame, Some(*slot)));
        }
    }
    slots
}

/// Raises the epoch of each class part (`ClassPart`) that differs between `old` and `new`: a field whose atom or
/// kind changed, and the layout where the atoms did, a class past either's end included.
fn bump_classes(epochs: &mut Vec<Vec<u64>>, old: &[Vec<(u32, Val)>], new: &[Vec<(u32, Val)>]) {
    let len = old.len().max(new.len());
    if epochs.len() < len {
        epochs.resize(len, Vec::new());
    }
    let none: &[(u32, Val)] = &[];
    for (at, parts) in epochs.iter_mut().enumerate().take(len) {
        let (old, new) = (
            old.get(at).map_or(none, Vec::as_slice),
            new.get(at).map_or(none, Vec::as_slice),
        );
        if old == new {
            continue;
        }
        let fields = old.len().max(new.len());
        if parts.len() <= fields {
            parts.resize(fields + 1, 0);
        }
        if !old
            .iter()
            .map(|(atom, _)| atom)
            .eq(new.iter().map(|(atom, _)| atom))
        {
            parts[LAYOUT as usize] += 1;
        }
        for field in 0..fields {
            if old.get(field) != new.get(field) {
                parts[field + 1] += 1;
            }
        }
    }
}

/// Whether the facts kept whole (`shared`) changed from `seen` to `now`: every fact but the environments, classes,
/// arrays, pushed values, makers, records and the settled flag, compared with those taken out of `seen` and set aside
/// in `now`, then put back.
fn shared_changed(seen: &mut Facts, now: &mut Facts) -> bool {
    seen.env.clear();
    seen.classes.clear();
    seen.arrays.clear();
    seen.grown.clear();
    seen.parents.clear();
    seen.boxed = Default::default();
    seen.settled = now.settled;
    let env = std::mem::take(&mut now.env);
    let classes = std::mem::take(&mut now.classes);
    let arrays = std::mem::take(&mut now.arrays);
    let grown = std::mem::take(&mut now.grown);
    let parents = std::mem::take(&mut now.parents);
    let boxed = std::mem::take(&mut now.boxed);
    let changed = seen != now;
    (now.env, now.classes, now.arrays, now.grown) = (env, classes, arrays, grown);
    (now.parents, now.boxed) = (parents, boxed);
    changed
}

/// The epoch at `at` of `epochs`, one per function.
fn epoch_of(epochs: &[u64], at: u32) -> u64 {
    epochs.get(at as usize).copied().unwrap_or(0)
}

/// Raises the epoch of each entry that differs between `old` and `new`, one past either's end included.
/// `bump_each` over two bitsets: a member, a bit or the set's length differing at an index changes its epoch.
fn bump_bits(epochs: &mut Vec<u64>, old: &BitSet, new: &BitSet) {
    let len = old.len().max(new.len());
    if epochs.len() < len {
        epochs.resize(len, 0);
    }
    let at_index = |set: &BitSet, at: usize| (at < set.len()).then(|| set.contains(at));
    for (at, epoch) in epochs.iter_mut().enumerate().take(len) {
        if at_index(old, at) != at_index(new, at) {
            *epoch += 1;
        }
    }
}

fn bump_each<T: PartialEq>(epochs: &mut Vec<u64>, old: &[T], new: &[T]) {
    let len = old.len().max(new.len());
    if epochs.len() < len {
        epochs.resize(len, 0);
    }
    for (at, epoch) in epochs.iter_mut().enumerate().take(len) {
        if old.get(at) != new.get(at) {
            *epoch += 1;
        }
    }
}
