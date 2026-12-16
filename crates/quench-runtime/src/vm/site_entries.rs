//! Per-site entries for property adds, field sets and method calls, and their site tables.


use super::*;
use quench_edge::{ShapeId, LayoutId};

/// One cached property-add transition: an extensible ordinary object of `source_shape` whose
/// prototype chain still has exactly the `prototype_depth` shapes interned at `chain`
/// (`Vm::field_add_chains`) gains `atom` at `slot` and moves to `target_shape`.
///
/// 36 bytes: atom, source and target shapes, chain (16), layouts (8), proved link (8), slot and
/// depth (3), padded. The chain proof is no cell: the entry rests on its chain's fact (`FieldKey`).
///
#[derive(Clone, Copy)]
pub(in crate::vm) struct FieldAddCache {
    pub(in crate::vm) atom: Atom,
    pub(in crate::vm) source_shape: ShapeId,
    pub(in crate::vm) target_shape: ShapeId,
    pub(in crate::vm) slot: u16,
    /// The layouts of the receiver that recorded the add and of the record it moves to
    /// (`Transition::layouts`), which the staged rows guard and store.
    pub(in crate::vm) layouts: [LayoutId; 2],
    pub(in crate::vm) prototype_depth: u8,
    /// Where the chain's prototype shapes are interned (`Vm::field_add_chains`).
    pub(in crate::vm) chain: u32,
    /// The receiver's prototype link a walk last proved the chain for, or `None`. The proof rests on
    /// the chain's fact (`FieldKey::chain`): a change to the chain empties the entry, so a set entry
    /// that holds a link is proved.
    pub(in crate::vm) proved: Option<ProtoLink>,
}

// Keep the entry compact: a monomorphic add site's set is its first entry, a length and a box.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<FieldAddCache>() == 36);

/// The prototype shapes a cached add must find again (`Vm::add_prototype_guard`), nearest
/// first, before an entry interns them as its chain.
#[derive(Clone, Copy)]
pub(in crate::vm) struct AddPrototypeGuard {
    pub(in crate::vm) depth: u8,
    pub(in crate::vm) shapes: [ShapeId; FIELD_ADD_CACHE_MAX_PROTO_DEPTH],
}

impl AddPrototypeGuard {
    pub(in crate::vm) const EMPTY: Self = Self {
        depth: 0,
        shapes: [ShapeId::from_raw(NO_FIELD_RECEIVER); FIELD_ADD_CACHE_MAX_PROTO_DEPTH],
    };
    pub(in crate::vm) fn shapes(&self) -> &[ShapeId] {
        &self.shapes[..usize::from(self.depth)]
    }
}

impl FieldAddCache {
    pub(in crate::vm) const EMPTY: Self = Self {
        atom: Atom::from_raw(u32::MAX),
        source_shape: ShapeId::from_raw(NO_FIELD_RECEIVER),
        target_shape: ShapeId::from_raw(NO_FIELD_RECEIVER),
        slot: 0,
        layouts: [LayoutId::from_raw(0); 2],
        prototype_depth: 0,
        chain: 0,
        proved: None,
    };
    /// The shape transition the entry caches, as the staged add row takes it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn transition(&self) -> Transition {
        Transition {
            before: self.source_shape,
            after: self.target_shape,
            slot: self.slot,
            layouts: self.layouts,
        }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn matches(&self, shape: ShapeId, atom: Atom) -> bool {
        self.source_shape == shape && self.atom == atom
    }

    /// Whether the entry's chain was proved for a receiver whose prototype `link` names.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn proved_for(&self, link: ProtoLink) -> bool {
        self.proved == Some(link)
    }

    /// Whether this entry's proof rests on `key`: its chain proved under the key's link and depth.
    pub(in crate::vm) fn rests_on(&self, key: FieldKey) -> bool {
        self.proved == Some(key.link()) && self.prototype_depth == key.depth()
    }
}

/// The add transitions one site remembers, oldest first. The first lives in the set and the
/// rest, up to `FIELD_ADD_CACHE_WAYS`, in a box made when a second arrives: a site is nearly
/// always monomorphic (1413 of 1426 sets in npm TypeScript, every set but one in V8-v7, census
/// 2026-10-23), and four inline ways cost each site the room of four entries.
pub(in crate::vm) struct FieldAddCacheSet {
    pub(in crate::vm) len: u8,
    pub(in crate::vm) first: FieldAddCache,
    pub(in crate::vm) rest: Option<Box<[FieldAddCache; FIELD_ADD_CACHE_WAYS - 1]>>,
}

impl FieldAddCacheSet {
    pub(in crate::vm) const EMPTY: Self = Self {
        len: 0,
        first: FieldAddCache::EMPTY,
        rest: None,
    };
    /// The entries after the first, as many as the set holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn rest(&self) -> &[FieldAddCache] {
        match &self.rest {
            Some(rest) => &rest[..usize::from(self.len).saturating_sub(1)],
            None => &[],
        }
    }
    /// Every entry, oldest first.
    pub(in crate::vm) fn entries(&self) -> impl Iterator<Item = &FieldAddCache> {
        let first = (self.len > 0).then_some(&self.first);
        first.into_iter().chain(self.rest())
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn find(&self, source_shape: ShapeId, atom: Atom) -> Option<FieldAddCache> {
        let matches =
            |cache: &&FieldAddCache| cache.source_shape == source_shape && cache.atom == atom;
        if self.len > 0 && matches(&&self.first) {
            return Some(self.first);
        }
        self.rest().iter().find(|cache| cache.matches(source_shape, atom)).copied()
    }
    /// `find`, preferring the entry whose chain proof holds for a receiver whose prototype
    /// `link` names: receivers of one shape under different prototypes (subclasses whose
    /// constructors share their parent's stores) each keep an entry of their chain. With the
    /// entry, whether its proof holds, read once here.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn find_for(
        &self,
        source_shape: ShapeId,
        atom: Atom,
        link: ProtoLink,
    ) -> Option<(FieldAddCache, bool)> {
        let mut rest = self.rest().iter();
        let first = if self.len > 0 && self.first.matches(source_shape, atom) {
            &self.first
        } else {
            rest.find(|cache| cache.matches(source_shape, atom))?
        };
        if first.proved_for(link) {
            return Some((*first, true));
        }
        let proved = rest.find(|cache| cache.matches(source_shape, atom) && cache.proved_for(link));
        Some(match proved {
            Some(cache) => (*cache, true),
            None => (*first, false),
        })
    }
    /// Empties the entries whose proof rests on `key` (`FieldAddCache::rests_on`).
    pub(in crate::vm) fn forget_resting_on(&mut self, key: FieldKey) {
        let len = usize::from(self.len);
        if len > 0 && self.first.rests_on(key) {
            self.first = FieldAddCache::EMPTY;
        }
        if let Some(rest) = self.rest.as_deref_mut() {
            for entry in rest[..len.saturating_sub(1)].iter_mut().filter(|entry| entry.rests_on(key)) {
                *entry = FieldAddCache::EMPTY;
            }
        }
    }
    /// The indexes of the entries for receivers of `source_shape` adding `atom`, one per
    /// prototype chain the site recorded.
    pub(in crate::vm) fn matching(
        &self,
        source_shape: ShapeId,
        atom: Atom,
    ) -> impl Iterator<Item = usize> + '_ {
        self.entries()
            .enumerate()
            .filter(move |(_, cache)| cache.matches(source_shape, atom))
            .map(|(index, _)| index)
    }
    pub(in crate::vm) fn entry(&self, index: usize) -> &FieldAddCache {
        if index == 0 {
            &self.first
        } else {
            &self.rest()[index - 1]
        }
    }
    pub(in crate::vm) fn entry_mut(&mut self, index: usize) -> &mut FieldAddCache {
        if index == 0 {
            &mut self.first
        } else {
            &mut self
                .rest
                .as_deref_mut()
                .expect("a later entry lives in the box")[index - 1]
        }
    }
    /// Replaces the entry for the same source shape, atom and prototype chain shapes, else
    /// appends, evicting the oldest entry when the set is full.
    pub(in crate::vm) fn insert(&mut self, cache: FieldAddCache) {
        // A replacement moves to the end. A full set drops its oldest entry.
        let len = usize::from(self.len);
        let existing = self.entries().position(|entry| {
            entry.matches(cache.source_shape, cache.atom)
                && entry.prototype_depth == cache.prototype_depth
                && entry.chain == cache.chain
        });
        let remove = match existing {
            Some(index) => index,
            None if len == FIELD_ADD_CACHE_WAYS => 0,
            None => {
                self.len += 1;
                len
            }
        };
        if self.len == 1 {
            self.first = cache;
            return;
        }
        let rest = self.rest.get_or_insert_with(|| Box::new([FieldAddCache::EMPTY; FIELD_ADD_CACHE_WAYS - 1]));
        let last = usize::from(self.len) - 1;
        if remove == 0 {
            self.first = rest[0];
        }
        // The tail starts at logical index one. Shift just the entries after the removal.
        rest.copy_within(remove.max(1)..last, remove.saturating_sub(1));
        rest[last - 1] = cache;
    }
}

pub const NO_FIELD_ADD_SET: u32 = u32::MAX;

pub(in crate::vm) const NO_MEGAMORPHIC_FIELD: u32 = u32::MAX;

/// The share of all cache sites, as a divisor, up to which an invalidation resets the
/// written sites one by one: each costs four scattered stores against a sequential fill of
/// every site's entries (Node's library wires prototypes hundreds of times at load, each an
/// invalidation that had refilled every table).
pub(in crate::vm) const FIELD_CACHE_SPARSE_RESET_SHARE: usize = 8;

// Bound each site's overflow to 256 recorded shapes; unseen shapes keep the generic fallback.
pub(in crate::vm) const FIELD_MEGAMORPHIC_LIMIT: usize = 256;

#[quench_macros::test_visible]
pub(in crate::vm) struct FieldCacheSet {
    pub(in crate::vm) len: u8, // AUDIT(TOD-2542 #51) open work order (do it, then delete this comment; never delete it unfixed): replace the five sentinel tables with enum FieldSite {Uninit, Mono, Poly, Mega(Hashed|Saturated)}; a saturated insert must not drop silently.
    /// Whether any entry recorded an own field (`NO_FIELD_HOLDER`); a set without one names
    /// only prototype holders, so a read probes no own entry.
    pub(in crate::vm) holds_own: bool,
    pub(in crate::vm) entries: [FieldCache; crate::vm::tier_policy::POLYMORPHISM],
    pub(in crate::vm) overflow: Option<field_overflow::OverflowEntries>,
}

#[quench_macros::test_visible]
#[derive(Clone)]
pub(in crate::vm) struct MethodCache {
    pub(in crate::vm) shape: ShapeId,
    pub(in crate::vm) atom: Atom,
    pub(in crate::vm) proto: Value,
    pub(in crate::vm) callee: Value,
    pub(in crate::vm) fact: MethodFact,
    pub(in crate::vm) target: Option<CallTarget>,
}

/// The edge fact a method cache entry stands on: `owner`, the receiver itself at `depth` 0
/// else the prototype `depth` links up, holds `callee` as a data property. Proved once when
/// the entry is recorded. `resting` is the key of the dependent the entry rests on
/// (`MethodSites::dependent_of`): the values of the owner's shape and the chain of the
/// prototypes between the receiver's prototype and the owner. A write to either retires that
/// dependent, which empties the entry, so a hit checks nothing for it. `None` only in an empty way.
#[quench_macros::test_visible]
#[derive(Clone)]
pub(in crate::vm) struct MethodFact {
    pub(in crate::vm) owner: Value,
    pub(in crate::vm) depth: u16,
    pub(in crate::vm) resting: Option<method_cache::MethodKey>,
}

impl MethodFact {
    /// Whether this entry rests on the dependent of `key`.
    pub(in crate::vm) fn rests_on(&self, key: method_cache::MethodKey) -> bool {
        self.resting == Some(key)
    }
}

#[quench_macros::test_visible]
pub(in crate::vm) struct MethodCacheSet {
    pub(in crate::vm) site: usize,
    pub(in crate::vm) len: u8,
    pub(in crate::vm) entries: [MethodCache; crate::vm::tier_policy::POLYMORPHISM],
}

#[cfg(test)]
mod field_add_tests {
    use super::*;

    #[test]
    fn replacements_move_to_the_end_and_lookup_prefers_the_proved_link() {
        let mut set = FieldAddCacheSet::EMPTY;
        let atom = Atom::from_raw(7);
        let shape = ShapeId::from_raw(3);
        let entry = |chain| FieldAddCache {
            source_shape: shape,
            atom,
            chain,
            prototype_depth: 1,
            proved: Some(ProtoLink::from_bits(chain)),
            ..FieldAddCache::EMPTY
        };
        let lookup = |set: &FieldAddCacheSet, link| {
            set.find_for(shape, atom, ProtoLink::from_bits(link)).map(|(cache, proved)| (cache.chain, proved))
        };
        assert_eq!(lookup(&set, 1), None);
        set.insert(entry(1));
        set.insert(entry(1));
        assert!(set.rest.is_none());
        for chain in 2..=4 {
            set.insert(entry(chain));
        }
        set.insert(entry(2));
        assert_eq!(lookup(&set, 2), Some((2, true)));
        assert_eq!(lookup(&set, 5), Some((1, false)));
        set.insert(entry(5));
        assert_eq!(set.entries().map(|e| e.chain).collect::<Vec<_>>(), [3, 4, 2, 5]);
        assert_eq!(lookup(&set, 1), Some((3, false)));
        assert!(set.find(shape, Atom::from_raw(8)).is_none());
    }
}
