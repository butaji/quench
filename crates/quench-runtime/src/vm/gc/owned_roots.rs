//! The owned-root edges a collection traces: edges kept outside their owner's cell, indexed by
//! owner, the filter that answers which owners hold any, and the gathering of those edges.

use super::*;
use smallvec::SmallVec;

/// Edges kept outside their owner's cell (descriptors, promise job and continuation tables),
/// indexed by owner for the collection that derived them. Owners hold one to three such
/// edges, so the first two stay inline.
pub(super) type OwnedRoots = FxHashMap<Value, SmallVec<[Value; OWNED_ROOTS_INLINE]>>;

const OWNED_ROOTS_INLINE: usize = 2;

impl Vm {
    pub(super) fn gather_owned_roots(&mut self, full: bool) -> (OwnedRoots, Vec<Value>) {
        // Out-of-cell metadata belongs to its object. Derive the edge index for
        // this collection and visit it only when the owner becomes reachable.
        let mut owned_roots =
            OwnedRoots::with_capacity_and_hasher(self.reuse.owned_root_count, Default::default());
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
        self.reuse.owned_root_count = owned_roots.len();
        let mut external_roots = if full {
            Vec::new()
        } else {
            owned_roots
                .iter()
                .filter(|(owner, _)| self.heap.is_old(**owner))
                .flat_map(|(_, edges)| edges.iter().copied())
                .collect::<Vec<_>>()
        };
        if !full {
            self.append_minor_side_descriptor_roots(&mut external_roots);
        }
        (owned_roots, external_roots)
    }

    fn append_minor_side_descriptor_roots(&self, external_roots: &mut Vec<Value>) {
        for &(owner, descriptor) in &self.atom.meta_hooks.old_to_young_side_descriptors {
            if self.atom.meta_hooks.side_descriptors.get(&owner) == Some(&descriptor)
                && self.heap.is_old(owner)
                && !self.heap.is_old(descriptor)
            {
                external_roots.push(descriptor);
            }
        }
        for (&proto, &descriptor) in &self.atom.meta_hooks.proto_default_descriptors {
            if self.heap.is_old(proto)
                && descriptor.heap_index().is_some()
                && !self.heap.is_old(descriptor)
            {
                external_roots.push(descriptor);
            }
        }
    }
}
