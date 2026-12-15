//! iterator protocol: spread collection.

use super::*;
use crate::vm::intact_fuses::{MAP_ITERATION_MEMO, SET_ITERATION_MEMO, STRING_ITERATION_MEMO};
use quench_edge::ShapeId;

impl Vm {
    /// ArrayAccumulation of a spread: each value `source` iterates is appended to literal `array`.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn spread_into_array(
        &mut self,
        p: &ResidualProgram,
        array: Value,
        source: Value,
    ) -> Result<(), JsError> {
        if self.share_spread_elements(array, source) {
            return Ok(());
        }
        if let Some(values) = self.intact_iteration_values(source) {
            if self.append_literal_elements(array, &values) {
                return Ok(());
            }
            return self.with_call_roots([array, source], |vm| {
                vm.append_array_literal_elements(p, array, values)
            });
        }
        self.with_call_roots([array], |vm| {
            let roots = vm.iterable_to_rooted_list(p, source)?;
            let values = roots
                .iter()
                .map(|root| vm.heap.root_value(*root).unwrap())
                .collect::<Vec<_>>();
            let outcome = vm.append_array_literal_elements(p, array, values);
            for root in roots {
                vm.heap.release_root(root);
            }
            outcome
        })
    }

    /// `spread_into_array` of a `source` whose iteration runs no guest code
    /// (`intact_iteration_kind`), which then neither throws nor calls out: `true` once its
    /// values are appended to the dense literal `array`, `false` (nothing done) for any other.
    pub fn spread_intact_in_place(&mut self, array: Value, source: Value) -> bool {
        if self.share_spread_elements(array, source) {
            return true;
        }
        let Some(values) = self.intact_iteration_values(source) else {
            return false;
        };
        if self.append_literal_elements(array, &values) {
            return true;
        }
        // Not a dense literal after all: the general step appends what it iterates again,
        // which an intact source yields the same.
        false
    }

    pub(in crate::vm) fn iterable_to_rooted_list(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<Vec<RootId>, JsError> {
        if let Some(values) = self.intact_iteration_values(source) {
            return Ok(values
                .into_iter()
                .map(|value| self.heap.root(value))
                .collect());
        }
        let iterator = self.get_iterator(p, source)?;
        self.rooted_iterator_values(p, iterator)
    }

    /// The values iterating `source` yields where no step can run guest code
    /// (`intact_iteration_kind`), so copying them creates no iterator or result object and is
    /// observably the same: an array's present own data elements (`present_dense_elements`),
    /// a Set's live values, a Map's entries as new `[key, value]` arrays, a string's code points.
    pub(in crate::vm) fn intact_iteration_values(&mut self, source: Value) -> Option<Vec<Value>> {
        let kind = self.intact_iteration_kind(source)?;
        self.iteration_source_values(kind, source)
    }

    /// `intact_iteration_values` of a `source` already proved to be `kind`.
    pub(in crate::vm) fn iteration_source_values(
        &mut self,
        kind: IterationSource,
        source: Value,
    ) -> Option<Vec<Value>> {
        match kind {
            IterationSource::Array => {
                let length = self.heap.array(source)?.element_len(&self.heap.extras_arena, &self.heap.element_arena);
                self.present_dense_elements(source, 0..length)
                    .map(|values| values.into_owned())
            }
            IterationSource::Set => self
                .heap
                .set_entries(source)
                .map(|entries| entries.to_vec()),
            IterationSource::Map => {
                let pairs = self.intact_map_pairs(source)?;
                Some(
                    pairs
                        .into_iter()
                        .map(|pair| self.iterator_item_value((pair[0], Some(pair[1]))))
                        .collect(),
                )
            }
            IterationSource::String => {
                let mut values = Vec::new();
                let mut position = 0;
                while let Some(((value, _), after)) =
                    self.collection_iterator_item(IteratorKind::String, source, position)
                {
                    values.push(value);
                    position = after;
                }
                Some(values)
            }
        }
    }

    /// The live entries of a Map that iterates intact (`IterationSource::Map`).
    pub(in crate::vm) fn intact_map_pairs(&self, source: Value) -> Option<Vec<[Value; 2]>> {
        self.heap
            .map_entries(source)
            .map(|entries| entries.iter().map(|(key, value)| [key, value]).collect())
    }

    /// What iterating `source` is where every step runs an intrinsic over a store no step's
    /// code can change: its `@@iterator` is the realm's intrinsic and so is the `next` of the
    /// iterator it makes (the realm's fuses, `IntactFuse`), reading data properties only. An
    /// ordinary Array (`array_iteration_intact`), Set or Map with no own `@@iterator` under
    /// its realm's prototype, or a primitive string.
    pub fn intact_iteration_kind(&mut self, source: Value) -> Option<IterationSource> {
        if self.array_iteration_intact(source) {
            return Some(IterationSource::Array);
        }
        if self.heap.is_string(source) {
            let pair = [
                (IntactFuse::StringIterator, self.fuse_holder(IntactFuse::StringIterator)),
                (IntactFuse::StringIteratorNext, self.fuse_holder(IntactFuse::StringIteratorNext)),
            ];
            return self
                .iteration_fuses_intact(STRING_ITERATION_MEMO, pair)
                .then_some(IterationSource::String);
        }
        // The prototype holds `@@iterator`: the realm's own `Set.prototype` or `Map.prototype`,
        // or another realm's (a script loaded as its own realm makes its collections there),
        // whose intrinsic the fuse at that prototype proves. The iterators every realm makes
        // share one prototype, the realm's `next` fuse.
        let (kind, memo, holder, iterator, next) = match self.heap.object(source) {
            Some(object) if self.heap.is_set(source) && !object.has_side_descriptors(&self.heap.extras_arena) => (
                IterationSource::Set,
                SET_ITERATION_MEMO,
                object.proto(),
                IntactFuse::SetIterator,
                IntactFuse::SetIteratorNext,
            ),
            Some(object) if self.heap.is_map(source) && !object.has_side_descriptors(&self.heap.extras_arena) => (
                IterationSource::Map,
                MAP_ITERATION_MEMO,
                object.proto(),
                IntactFuse::MapIterator,
                IntactFuse::MapIteratorNext,
            ),
            _ => return None,
        };
        self.collection_shape_intact(source)?;
        let pair = [(iterator, holder), (next, self.fuse_holder(next))];
        (self.heap.object(holder).is_some() && self.iteration_fuses_intact(memo, pair))
            .then_some(kind)
    }

    /// Whether the shape of the collection `source` has no own `@@iterator`, and records the
    /// shape as the one checked when it is not a dictionary (`collection_iteration_shape`).
    fn collection_shape_intact(&mut self, source: Value) -> Option<()> {
        let shape = self.object_data(source)?.shape();
        if self.shape.collection_iteration.map(ShapeId::from_raw) != Some(shape) {
            let symbol = self.iterator_symbol_key()?;
            if self.property_shape_slot(shape, symbol).is_some() {
                return None;
            }
            if !self.shape_is_dictionary(shape) {
                self.shape.collection_iteration = Some(shape.raw());
            }
        }
        Some(())
    }

    /// The prototype of a `kind` iterator over `source`, which must be the collection it iterates.
    fn collection_iterator_prototype(
        &self,
        source: Value,
        kind: IteratorKind,
    ) -> Result<Value, JsError> {
        let valid = match kind {
            IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::MapEntries => {
                self.heap.is_map(source)
            }
            IteratorKind::SetValues | IteratorKind::SetEntries => self.heap.is_set(source),
            _ => false,
        };
        if !valid {
            return Err(JsError("collection iterator receiver is invalid".into()));
        }
        match kind {
            IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::MapEntries => {
                Ok(self.proto.map_iterator)
            }
            IteratorKind::SetValues | IteratorKind::SetEntries => Ok(self.proto.set_iterator),
            _ => Err(JsError("collection iterator kind is invalid".into())),
        }
    }

    pub fn collection_iterator(
        &mut self,
        source: Value,
        kind: IteratorKind,
    ) -> Result<Value, JsError> {
        let prototype = self.collection_iterator_prototype(source, kind)?;
        let iterator = self.heap.alloc_iterator(IteratorRecord::new(
            Self::empty_object(prototype),
            source,
            kind.code(),
            crate::heap::IteratorExt::default(),
        ));
        let registered = self.heap.register_collection_iterator(source, iterator);
        // Finished and collected iterators stay registered until the collection compacts or
        // clears; pruning at each doubling bounds the registry by twice its running iterators
        // at an amortized constant cost per registration.
        if registered >= ITERATOR_REGISTRY_PRUNE_START && registered.is_power_of_two() {
            self.heap.move_collection_iterators(source, |slot| slot);
        }
        Ok(iterator)
    }
}
