//! The owned-root edges a collection traces: edges kept outside their owner's cell, indexed by
//! owner, the filter that answers which owners hold any, and the gathering of those edges.

use super::*;
use smallvec::SmallVec;

/// Edges kept outside their owner's cell (descriptors, promise job and continuation tables),
/// indexed by owner for the collection that derived them. Owners hold one to three such
/// edges, so the first two stay inline.
pub(super) type OwnedRoots = FxHashMap<Value, SmallVec<[Value; OWNED_ROOTS_INLINE]>>;

/// Filter bits per owned-roots owner: a marked object probes the map only when its bit is
/// set, so the hundreds of owners cost the millions of marked objects one bit test each.
const OWNED_ROOT_FILTER_BITS_PER_OWNER: usize = 16;

/// Which owners `OwnedRoots` may hold: one bit per owner, by a hash of its identity.
pub(super) struct OwnedRootFilter {
    words: Vec<u64>,
    /// `words.len() * 64 - 1`; the bit count is a power of two.
    mask: usize,
}

impl OwnedRootFilter {
    pub(super) fn new(roots: &OwnedRoots) -> Self {
        // No owner holds roots: no probe can hit, and `may_hold` reads the empty words.
        if roots.is_empty() {
            return Self {
                words: Vec::new(),
                mask: 0,
            };
        }
        let bits = (roots.len() * OWNED_ROOT_FILTER_BITS_PER_OWNER)
            .next_power_of_two()
            .max(u64::BITS as usize);
        let mut filter = Self {
            words: vec![0; bits / u64::BITS as usize],
            mask: bits - 1,
        };
        for owner in roots.keys() {
            let bit = filter.bit(*owner);
            filter.words[bit / u64::BITS as usize] |= 1 << (bit % u64::BITS as usize);
        }
        filter
    }

    #[inline(always)]
    fn bit(&self, owner: Value) -> usize {
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        owner.hash(&mut hasher);
        // The high bits of the multiplicative hash spread consecutive heap indices.
        (hasher.finish() >> 32) as usize & self.mask
    }

    #[inline(always)]
    pub(super) fn may_hold(&self, owner: Value) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let bit = self.bit(owner);
        self.words[bit / u64::BITS as usize] & (1 << (bit % u64::BITS as usize)) != 0
    }
}
const OWNED_ROOTS_INLINE: usize = 2;

impl Vm {
    pub(super) fn gather_owned_roots(&mut self, full: bool) -> (OwnedRoots, Vec<Value>) {
        // Out-of-cell metadata belongs to its object. Derive the edge index for
        // this collection and visit it only when the owner becomes reachable.
        let mut owned_roots =
            OwnedRoots::with_capacity_and_hasher(self.gc_owned_root_count, Default::default());
        let mut own = |owner: Value, edge: Value| {
            if edge.heap_index().is_some() {
                owned_roots.entry(owner).or_default().push(edge);
            }
        };
        for ((owner, key), attributes) in &self.descriptors {
            for edge in key
                .symbol_value()
                .into_iter()
                .chain([attributes.getter, attributes.setter].into_iter().flatten())
            {
                own(*owner, edge);
            }
        }
        self.realm.promise.for_each_owned_edge(&mut own);
        self.gc_owned_root_count = owned_roots.len();
        let external_roots = if full {
            Vec::new()
        } else {
            owned_roots
                .iter()
                .filter(|(owner, _)| self.heap.is_old(**owner))
                .flat_map(|(_, edges)| edges.iter().copied())
                .collect::<Vec<_>>()
        };
        (owned_roots, external_roots)
    }
}
