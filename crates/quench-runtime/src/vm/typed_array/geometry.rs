//! TypedArray builtins: geometry.

use super::*;
use quench_edge::{ShapeId, LayoutId};

impl Vm {
    /// A read of a geometry name (`AtomClass::VIRTUAL_FIELD`) from typed array, DataView,
    /// Map or Set `object` that runs no guest code: the intrinsic accessor its chain resolves
    /// the name to, as a pure native read (`pure_native_getter_value`). `None` leaves the read to the
    /// general path: an own property of the name, an exotic or dictionary link, a data
    /// property or a script getter on the way.
    pub fn typed_array_geometry_read(&mut self, object: Value, atom: Atom) -> Option<Value> {
        self.typed_array_geometry_read_inline(object, atom)
    }

    /// `typed_array_geometry_read` inlined into its caller: a typed array's `length` site
    /// (`TYPED_LENGTH_SITE`) reads it once per loop test.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn typed_array_geometry_read_inline(&mut self, object: Value, atom: Atom) -> Option<Value> {
        let data = self.virtual_field_view(object)?;
        if data.has_side_descriptors(self.heap.extras_arena()) {
            return None;
        }
        let layout = data.layout_id();
        let proven = self.shape.typed_array_geometry.0[geometry_slot(atom, layout)]
            .borrow()
            .as_ref()
            .filter(|proof| proof.layout == layout && proof.atom == atom && proof.cell.holds())
            .map(|proof| proof.native);
        let native = match proven {
            Some(native) => native,
            None => {
                let (shape, prototype) = (data.shape(), data.proto());
                self.prove_geometry_getter(layout, shape, prototype, atom)?
            }
        };
        if native == Native::TypedArrayLengthGetter {
            if let Some(length) = self.typed_cached_length(object) {
                return Some(length);
            }
            // The view's entry is the length proved once: make it here, so the next read of
            // this view hits it rather than walking its buffer again.
            self.fill_typed_view(object);
            if let Some(length) = self.typed_cached_length(object) {
                return Some(length);
            }
        }
        self.pure_native_value(native, object)
    }

    /// The native getter `typed_array_geometry_read` reads `atom` through from a receiver of
    /// layout `layout`, own shape `shape` and prototype `prototype`, proved and recorded under
    /// the cell of its chain to the holder; `None` where the shape is a dictionary or holds the
    /// name, or no intrinsic native accessor answers.
    #[inline(never)]
    pub(super) fn prove_geometry_getter(
        &mut self,
        layout: LayoutId,
        shape: ShapeId,
        prototype: Value,
        atom: Atom,
    ) -> Option<Native> {
        if self.shape_is_dictionary(shape) || self.shape_slot(shape, atom).is_some() {
            return None;
        }
        let (getter, depth) = self.typed_array_geometry_getter(prototype, atom)?;
        let native = self.pure_native_getter(getter)?;
        // Every link up to the holder becomes a prototype first, so a later change to one
        // retires the proof's cell; marking one that was no prototype yet changes no layout.
        if let Some(cell) = u8::try_from(depth)
            .ok()
            .and_then(|depth| self.heap.chain_subjects(prototype, depth))
            .map(|subjects| self.heap.dependencies().chain_cell(&subjects))
        {
            *self.shape.typed_array_geometry.0[geometry_slot(atom, layout)].borrow_mut() =
                Some(TypedArrayGeometryProof {
                    layout,
                    atom,
                    cell,
                    native,
                });
        }
        Some(native)
    }

    /// The getter of the accessor `atom` names first along the ordinary prototypes from
    /// `prototype`, where no earlier link has the name, and the number of links to it.
    pub(super) fn typed_array_geometry_getter(
        &self,
        prototype: Value,
        atom: Atom,
    ) -> Option<(Value, usize)> {
        let key = PropertyKey::string(atom);
        let mut link = prototype;
        for depth in 1.. {
            let data = self.heap.ordinary_object(link)?;
            if data.has_side_descriptors(self.heap.extras_arena()) && self.descriptors.contains_key(&(link, key)) {
                return None;
            }
            // A dictionary link proves the name absent as any shape does: adding it moves
            // the link to a new shape. Its attributes live outside its transitions, so it
            // holds no accessor this proof keeps.
            if let Some(slot) = self.shape_slot(data.shape(), atom) {
                if self.shape_is_dictionary(data.shape()) {
                    return None;
                }
                let attributes = self.slot_attributes(data, slot)?;
                return attributes
                    .accessor
                    .then_some(attributes.getter)
                    .flatten()
                    .map(|getter| (getter, depth));
            }
            link = data.proto();
        }
        unreachable!("an unbounded walk returns from its loop")
    }
}
