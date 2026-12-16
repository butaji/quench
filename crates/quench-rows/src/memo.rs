//! The memo: the one code cache, generic in its key. A key names what a residual was made for; an entry is only ever
//! made by `lifecycle::install` or `lifecycle::publish`, so a memoized residual is live and generation-checked.
//! Retirement is eviction through the registry's index: `retire` bumps the dependency, the registry names the frames
//! that rested on it, and the memo evicts the keys of those frames (one map, frame to key, built at insert). The
//! evicted residuals are returned, so callers run their side effects outside any borrow. Nothing keeps history: an
//! evicted entry is gone.
//!
//! The incremental chain is three instances of this one type: `Memo<Key, Full, FactSet>` (abstract), `Memo<Key, Full, Program>`
//! (specialize on the interpreter), and a code memo whose build specializes on the emitting tier. Code readers are a
//! fourth, keyed by (code, owner).

use rustc_hash::FxHashMap as HashMap;
use std::hash::Hash;

use crate::admission::{Admission, Admitted, CodeBudget, Declined, admit};
use crate::binding::{Evidence, Stamp};
use crate::combinator::Combinator;
use crate::depth_state::DepthLevel;
use crate::lifecycle::{self, AffectedFrames, Change, Decline, Entry, Plan, Stale};
use crate::registry::{FrameId, Registry};
use crate::residual::{CensusLease, Certificate, Installed};

/// What a specialized residual is keyed by: the combinator and the stamps it was specialized under. Stamps are kept
/// sorted and unique, so key equality is set equality.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key<C = Combinator> {
    combinator: C,
    evidence: Evidence,
}

impl<C> Key<C> {
    pub fn single(combinator: C, stamp: Stamp) -> Self {
        Self { combinator, evidence: Evidence::One(stamp) }
    }

    pub fn new(combinator: C, evidence: Vec<Stamp>) -> Self {
        let stamps = Stamp::canonical(evidence);
        Self { combinator, evidence: Evidence::new(stamps.into()) }
    }
    pub fn combinator(&self) -> &C {
        &self.combinator
    }
    pub fn evidence(&self) -> &[Stamp] {
        self.evidence.as_slice()
    }
}

/// Why `get_or_specialize` returned no entry: the specializer declined, the cost model did not admit the plan, the
/// plan's generations no longer hold (nothing is memoized), or the key names evidence the plan does not rest on (a
/// caller's mistake, refused).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoError<F> {
    Declined(Decline<F>),
    Unadmitted(Declined),
    Stale(Stale),
    EvidenceMismatch,
}

/// The memo of residuals of type `R` at depth `D` by key `K`: live entries by key, and the frame-to-key index retirement reads.
pub struct Memo<K, D: DepthLevel, R> {
    entries: HashMap<K, Live<D, R>>,
    frames: HashMap<FrameId, K>,
    installed: Installed,
}

/// A live entry with the census lease its exits hold: evicting the entry releases them.
struct Live<D: DepthLevel, R> {
    entry: Entry<D, R>,
    _census: CensusLease,
}

impl<D: DepthLevel, R> Live<D, R> {
    fn new(entry: Entry<D, R>, installed: &Installed) -> Self {
        let census = installed.add(entry.certificate());
        Self { entry, _census: census }
    }
}

impl<K, D: DepthLevel, R> Default for Memo<K, D, R> {
    fn default() -> Self {
        Self {
            entries: HashMap::default(),
            frames: HashMap::default(),
            installed: Installed::default(),
        }
    }
}

impl<K: Eq + Hash + Clone, D: DepthLevel, R> Memo<K, D, R> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `key` has a live entry.
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// The residual of the live entry for `key`, if this memo holds one.
    pub fn get(&self, key: &K) -> Option<&R> {
        self.entries.get(key).map(|live| live.entry.residual())
    }

    /// The residual of the live entry whose frame is `frame`, if this memo holds it.
    pub fn residual_of(&self, frame: FrameId) -> Option<&R> {
        let key = self.frames.get(&frame)?;
        self.entries.get(key).map(|live| live.entry.residual())
    }

    /// The Jones census of the live entries: the exit edges of the classified `Exiting` residuals they keep.
    pub fn jones_count(&self) -> usize {
        self.installed.jones_count()
    }

    /// Makes `entry` live under `key`. Only an `Entry<D, _>` (made by `lifecycle`) can be inserted, and the caller
    /// checks that `key` is absent: a memo holds one entry per key.
    pub fn insert(&mut self, key: K, entry: Entry<D, R>) -> &Entry<D, R> {
        // A different consumer may have retired this slot without forwarding the change.
        // Reuse proves the old occupant is dead. Evict it before the slot names its new key.
        if let Some(previous) = self.frames.insert(entry.frame(), key.clone()) {
            self.entries.remove(&previous);
        }
        &self.entries.entry(key).or_insert_with(|| Live::new(entry, &self.installed)).entry
    }

    /// Installs `plan` under `key` with its exit `certificate`, admitted by the cost model (`admitted`), through
    /// `lifecycle::install`. A stale plan is an error and nothing is inserted. The caller checks that `key` is absent.
    pub fn install_keyed(
        &mut self,
        key: K,
        plan: Plan<D, R>,
        certificate: Certificate,
        admitted: Admitted,
        registry: &mut impl Registry,
    ) -> Result<&Entry<D, R>, Stale> {
        let entry = lifecycle::install(plan, certificate, admitted, registry)?;
        Ok(self.insert(key, entry))
    }

    /// Bumps `change`'s dependency once, evicts every entry whose frame the registry retired, and returns the retired
    /// frames with the keys and residuals evicted. The other entries stay.
    pub fn retire(&mut self, registry: &mut impl Registry, change: &Change) -> (AffectedFrames, Vec<(K, R)>) {
        let affected = lifecycle::invalidate(*change, registry);
        let evicted = self.follow(&affected);
        (affected, evicted)
    }

    /// Evicts what `affected` retired, for a memo that did not perform the bump (the other memos of one registry).
    pub fn follow(&mut self, affected: &AffectedFrames) -> Vec<(K, R)> {
        affected.frames.iter().filter_map(|frame| self.drop_frame(*frame)).collect()
    }

    /// Evicts the entries whose frame `live` no longer holds, and returns their residuals: what a change retired in the
    /// registry without this memo following it, so the memo frees them.
    pub fn sweep(&mut self, live: impl Fn(FrameId) -> bool) -> Vec<R> {
        let dead: Vec<FrameId> = self.frames.keys().copied().filter(|frame| !live(*frame)).collect();
        dead.into_iter().filter_map(|frame| self.drop_frame(frame).map(|(_, residual)| residual)).collect()
    }

    /// Removes the entry of `frame` and returns its key and residual. The caller frees the frame in the registry when
    /// no change retired it (a dead consumer's release).
    pub fn drop_frame(&mut self, frame: FrameId) -> Option<(K, R)> {
        let key = self.frames.remove(&frame)?;
        let live = self.entries.remove(&key)?;
        Some((key, live.entry.retire().into_residual()))
    }

    /// Removes every entry and returns them, so the caller frees their frames (`Dependencies::release`) when no change
    /// retired them.
    pub fn drain(&mut self) -> Vec<Entry<D, R>> {
        self.frames.clear();
        self.entries.drain().map(|(_, live)| live.entry).collect()
    }

    /// Removes the live entry of `key` and returns it, so the caller frees its frame (`Dependencies::release`) when no
    /// change retired it: a key's entry is replaced by removing it, then inserting the new one.
    pub fn remove(&mut self, key: &K) -> Option<Entry<D, R>> {
        let live = self.entries.remove(key)?;
        self.frames.remove(&live.entry.frame());
        Some(live.entry)
    }

    /// The bytes of the entries and the frame index: the memo's footprint.
    pub fn memory_bytes(&self) -> usize {
        self.entries.capacity() * size_of::<(K, Live<D, R>)>() + self.frames.capacity() * size_of::<(FrameId, K)>()
    }
}

impl<C: Clone + Eq + Hash, D: DepthLevel, R> Memo<Key<C>, D, R> {
    /// The live entry for `key`, specializing it with `build` on a miss. A hit never runs `build` and spends no budget.
    /// A miss is admitted by the cost model (`admission`, charged to `budget`) and installed with its exit
    /// `certificate` through `lifecycle::install`: a plan the model refuses, or one that is stale, is an error and
    /// nothing is inserted. A stale plan has already been admitted, so its budget is spent.
    pub fn get_or_specialize<F>(
        &mut self,
        registry: &mut impl Registry,
        admission: &Admission,
        budget: &mut CodeBudget,
        key: Key<C>,
        certificate: Certificate,
        build: impl FnOnce() -> Result<Plan<D, R>, Decline<F>>,
    ) -> Result<&Entry<D, R>, MemoError<F>> {
        if self.entries.contains_key(&key) {
            return Ok(&self.entries[&key].entry);
        }
        let plan = build().map_err(MemoError::Declined)?;
        if plan.stamps() != key.evidence() {
            return Err(MemoError::EvidenceMismatch);
        }
        let admitted = admit(admission, budget).map_err(MemoError::Unadmitted)?;
        self.install_keyed(key, plan, certificate, admitted, registry).map_err(MemoError::Stale)
    }
}

#[cfg(test)]
mod tests;
