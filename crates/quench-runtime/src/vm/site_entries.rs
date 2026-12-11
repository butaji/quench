//! Per-site entries for property adds, field sets and method calls, and their site tables.

use super::*;

/// One cached property-add transition: an extensible ordinary object of `source_shape` whose
/// prototype chain still has exactly the `prototype_depth` shapes interned at `chain`
/// (`Vm::field_add_chains`) gains `atom` at `slot` and moves to `target_shape`.
///
/// 48 bytes: proved chain cell (16), atom, source and target shapes, chain, proved prototype
/// (20), layouts (8), slot and depth (3), padded; an inline `[u32; FIELD_ADD_CACHE_MAX_PROTO_DEPTH]`
/// made it 72, though recorded adds prove at most a few prototypes and the sites of one
/// constructor's stores share one chain.
#[derive(Clone, Copy)]
pub(in crate::vm) struct FieldAddCache {
    pub(in crate::vm) atom: Atom,
    pub(in crate::vm) source_shape: u32,
    pub(in crate::vm) target_shape: u32,
    pub(in crate::vm) slot: u16,
    /// The layouts of the receiver that recorded the add and of the record it moves to
    /// (`Transition::layouts`), which the staged rows guard and store.
    pub(in crate::vm) layouts: [u32; 2],
    pub(in crate::vm) prototype_depth: u8,
    /// Where the chain's prototype shapes are interned (`Vm::field_add_chains`).
    pub(in crate::vm) chain: u32,
    /// The cell of the chain from `proved_prototype` a walk last proved (`Vm::chain_cell`), or
    /// `None`; while it holds the chain needs no walk. A change to another prototype leaves it.
    pub(in crate::vm) proved: Option<crate::heap::ChainCell>,
    /// The receiver's prototype link the proof holds for, compared undecoded; its death
    /// retires the cell, so it never outlives the record it names.
    pub(in crate::vm) proved_prototype: ProtoLink,
}

// Keep the entry compact: a monomorphic add site's set is its first entry, a length and a box.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<FieldAddCache>() == 48);

/// The prototype shapes a cached add must find again (`Vm::add_prototype_guard`), nearest
/// first, before an entry interns them as its chain.
#[derive(Clone, Copy)]
pub(in crate::vm) struct AddPrototypeGuard {
    pub(in crate::vm) depth: u8,
    pub(in crate::vm) shapes: [u32; FIELD_ADD_CACHE_MAX_PROTO_DEPTH],
}

impl AddPrototypeGuard {
    pub(in crate::vm) const EMPTY: Self = Self {
        depth: 0,
        shapes: [NO_FIELD_RECEIVER; FIELD_ADD_CACHE_MAX_PROTO_DEPTH],
    };
    pub(in crate::vm) fn shapes(&self) -> &[u32] {
        &self.shapes[..usize::from(self.depth)]
    }
}

impl FieldAddCache {
    pub(in crate::vm) const EMPTY: Self = Self {
        atom: u32::MAX,
        source_shape: NO_FIELD_RECEIVER,
        target_shape: NO_FIELD_RECEIVER,
        slot: 0,
        layouts: [0; 2],
        prototype_depth: 0,
        chain: 0,
        proved: None,
        proved_prototype: ProtoLink::NULL,
    };
    /// The shape transition the entry caches, as the staged add row takes it.
    #[inline(always)]
    pub(in crate::vm) fn transition(&self) -> Transition {
        Transition {
            before: self.source_shape,
            after: self.target_shape,
            slot: self.slot,
            layouts: self.layouts,
        }
    }
    /// Whether the chain proof (`proved`, `proved_prototype`) holds for a receiver whose
    /// prototype `link` names: then the chain needs no walk.
    #[inline(always)]
    pub(in crate::vm) fn proof_holds(&self, link: ProtoLink) -> bool {
        self.proved_prototype == link && self.proved.is_some_and(crate::heap::ChainCell::holds)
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
    #[inline(always)]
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
    #[inline(always)]
    pub(in crate::vm) fn find(&self, source_shape: u32, atom: Atom) -> Option<&FieldAddCache> {
        let matches =
            |cache: &&FieldAddCache| cache.source_shape == source_shape && cache.atom == atom;
        if self.len > 0 && matches(&&self.first) {
            return Some(&self.first);
        }
        self.rest().iter().find(matches)
    }
    /// `find`, preferring the entry whose chain proof holds for a receiver whose prototype
    /// `link` names: receivers of one shape under different prototypes (subclasses whose
    /// constructors share their parent's stores) each keep an entry of their chain. With the
    /// entry, whether its proof holds, read once here.
    #[inline(always)]
    pub(in crate::vm) fn find_for(
        &self,
        source_shape: u32,
        atom: Atom,
        link: ProtoLink,
    ) -> Option<(&FieldAddCache, bool)> {
        let first = self.find(source_shape, atom)?;
        if first.proof_holds(link) {
            return Some((first, true));
        }
        let proved = |cache: &&FieldAddCache| {
            cache.source_shape == source_shape && cache.atom == atom && cache.proof_holds(link)
        };
        Some(
            self.rest()
                .iter()
                .find(proved)
                .map_or((first, false), |cache| (cache, true)),
        )
    }
    /// The indexes of the entries for receivers of `source_shape` adding `atom`, one per
    /// prototype chain the site recorded.
    pub(in crate::vm) fn matching(
        &self,
        source_shape: u32,
        atom: Atom,
    ) -> impl Iterator<Item = usize> + '_ {
        self.entries()
            .enumerate()
            .filter(move |(_, cache)| cache.source_shape == source_shape && cache.atom == atom)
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
        let mut entries = [FieldAddCache::EMPTY; FIELD_ADD_CACHE_WAYS];
        let len = usize::from(self.len);
        for (slot, entry) in entries.iter_mut().zip(self.entries()) {
            *slot = *entry;
        }
        let kept = match entries[..len].iter().position(|entry| {
            // Interned chains are equal exactly when their offsets and lengths are.
            entry.source_shape == cache.source_shape
                && entry.atom == cache.atom
                && entry.prototype_depth == cache.prototype_depth
                && entry.chain == cache.chain
        }) {
            Some(index) => {
                entries.copy_within(index + 1..len, index);
                len - 1
            }
            None if len == FIELD_ADD_CACHE_WAYS => {
                entries.copy_within(1..len, 0);
                len - 1
            }
            None => len,
        };
        entries[kept] = cache;
        let len = kept + 1;
        self.first = entries[0];
        if len > 1 {
            let rest = self
                .rest
                .get_or_insert_with(|| Box::new([FieldAddCache::EMPTY; FIELD_ADD_CACHE_WAYS - 1]));
            rest[..len - 1].copy_from_slice(&entries[1..len]);
        }
        self.len = len as u8;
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
    pub(in crate::vm) overflow: Option<Box<FxHashMap<u64, FieldCache>>>, // AUDIT(TOD-2541 #71c) open work order (do it, then delete this comment; never delete it unfixed): Replace this FxHashMap with a flat per-site vector like megamorphic_fields; no hash table per site.
}

#[quench_macros::test_visible]
#[derive(Clone)]
pub(in crate::vm) struct MethodCache {
    pub(in crate::vm) shape: u32,
    pub(in crate::vm) atom: Atom,
    pub(in crate::vm) proto: Value,
    pub(in crate::vm) callee: Value,
    pub(in crate::vm) fact: MethodFact,
    pub(in crate::vm) target: Option<CallTarget>,
}

/// The edge fact a method cache entry stands on: `owner`, the receiver itself at `depth` 0
/// else the prototype `depth` links up, holds `callee` as a data property. Proved once when
/// the entry is recorded; `watch` (`heap::watch_prototype_values` on the owner's exact shape)
/// retires when the owner writes a value or changes its own layout, so a hit reads no slot and
/// compares no callee. `chain` (`heap::ChainCell` over the prototypes between the receiver's
/// prototype and the owner) retires when one of them changes its layout, as a shadowing add or
/// a new prototype link does; `None` where no prototype lies between. `watch` is `None` only in
/// an empty way.
#[quench_macros::test_visible]
#[derive(Clone)]
pub(in crate::vm) struct MethodFact {
    pub(in crate::vm) owner: Value,
    pub(in crate::vm) depth: u16,
    pub(in crate::vm) watch: Option<crate::heap::PrototypeValueWatch>,
    pub(in crate::vm) chain: Option<crate::heap::ChainCell>,
}

impl MethodFact {
    /// Whether the owner still holds what the entry recorded.
    #[inline(always)]
    pub(in crate::vm) fn holds(&self) -> bool {
        self.watch
            .as_ref()
            .is_some_and(|watch| watch.is_published())
            && self.chain.is_none_or(crate::heap::ChainCell::holds)
    }

    /// Whether the owner changed after the entry was recorded: its way is free again.
    pub(in crate::vm) fn retired(&self) -> bool {
        self.watch.is_some() && !self.holds()
    }
}

#[quench_macros::test_visible]
pub(in crate::vm) struct MethodCacheSet {
    pub(in crate::vm) site: usize,
    pub(in crate::vm) len: u8,
    pub(in crate::vm) entries: [MethodCache; crate::vm::tier_policy::POLYMORPHISM],
}
