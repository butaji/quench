//! The roots a counted collection adds beyond the marked objects: the shape edges not yet pinned,
//! and the edges the VM holds outside the heap, which a minor collection must trace as roots.

use super::*;

impl Vm {
    // A minor collection under counts (which re-marks the zero-count old records anything
    // uncounted names, `Heap::rc_pre_mark`) takes every edge the VM holds outside the heap
    // as a root; the edges of the shapes made since the last minor collection are pinned
    // instead, being written once, but an owned dictionary's change in place, so they are
    // roots every time.
    pub(super) fn append_incremental_roots(
        &self,
        shape_trace: &ParallelShapeTrace<'_>,
        full: bool,
        rc: bool,
        repin: bool,
        roots: &mut Vec<Value>,
        pins: &mut Vec<Value>,
    ) {
        if !full && rc {
            self.append_shape_edge_roots(shape_trace, repin, roots, pins);
            self.append_counted_roots(shape_trace.owned_roots, roots);
        }
    }

    /// The shape edges of the shapes a counted collection has not pinned yet, and of the owned
    /// dictionaries pinned ones, which change in place: rooted now, or pinned for later.
    fn append_shape_edge_roots(
        &self,
        shape_trace: &ParallelShapeTrace<'_>,
        repin: bool,
        roots: &mut Vec<Value>,
        pins: &mut Vec<Value>,
    ) {
        let shape_count = shape_trace.shape_count;
        let pinned = if repin {
            0
        } else {
            self.shape_state.rc_pinned_shapes.min(shape_count)
        };
        for shape in 0..pinned {
            if shape_lookup::is_owned_dictionary(&self.shape_state.shapes[shape]) {
                shape_trace.append_shape_edges(GcTraceKind::Collection, shape as u32, false, roots);
            }
        }
        for shape in pinned..shape_count {
            shape_trace.append_shape_edges(GcTraceKind::Collection, shape as u32, false, pins);
        }
    }

    /// The owned edges, dynamic strings, holder hints and private homes a counted collection
    /// traces as roots.
    fn append_counted_roots(&self, owned_roots: &OwnedRoots, roots: &mut Vec<Value>) {
        roots.extend(owned_roots.values().flatten().copied());
        if let Some(strings) = &self.atom_state.dynamic_strings {
            roots.extend(strings.values().copied());
        }
        roots.extend(
            self.field_state
                .holder_hints
                .holder
                .iter()
                .flat_map(|hint| [hint.holder, hint.value]),
        );
        roots.extend(
            self.field_state
                .holder_hints
                .getter
                .iter()
                .map(|hint| hint.holder),
        );
        roots.extend(
            self.field_state
                .holder_hints
                .own
                .iter()
                .flat_map(|hint| [hint.holder, hint.value]),
        );
        roots.extend(
            self.object_tables
                .private_homes
                .iter()
                .flat_map(|(key, home)| [key.environment, *home]),
        );
        self.shape_proofs
            .private_site_homes
            .for_each_value(|value| roots.push(value));
    }
}
