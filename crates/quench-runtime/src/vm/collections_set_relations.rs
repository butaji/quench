#[path = "collections_set_relations/set_like_walk.rs"]
mod set_like_walk;

enum SetRecord {
    Native {
        set: Value,
        root: RootId,
    },
    Like {
        size: f64,
        receiver_root: RootId,
        has_root: RootId,
        keys_root: RootId,
    },
}

/// A relation result's SameValueZero index: the slots of the result list under each hash, and
/// which slots a removal dropped (the list is compacted once, at the end).
#[derive(Default)]
struct SetResultIndex {
    slots: rustc_hash::FxHashMap<u64, smallvec::SmallVec<[u32; 2]>>,
    removed: crate::bitset::BitSet,
}

/// A union's result under construction: the values, their roots, and their index.
type SetUnionAcc = (Vec<Value>, Vec<RootId>, SetResultIndex);

impl SetResultIndex {
    /// The result list without the removed values, in insertion order.
    fn kept(&self, values: Vec<Value>) -> Vec<Value> {
        values
            .into_iter()
            .zip(0..self.removed.len())
            .filter(|&(_, slot)| !self.removed.contains(slot))
            .map(|(value, _)| value)
            .collect()
    }

    /// Compacts `values` in place, dropping the removed slots, when a removal happened.
    fn compact_into(&self, values: &mut Vec<Value>) {
        if !self.removed.is_empty() {
            *values = self.kept(std::mem::take(values));
        }
    }
}

enum SetRecordStep<T> {
    Continue(T),
    Stop(T),
}

enum SetRelationResult {
    Set,
    Boolean(bool),
}

impl SetRecord {
    fn size(&self, vm: &Vm) -> f64 {
        match self {
            Self::Native { set, .. } => vm
                .heap
                .set_entries(*set)
                .map_or(0.0, |entries| entries.len() as f64),
            Self::Like { size, .. } => *size,
        }
    }

    fn release(self, vm: &mut Vm) {
        match self {
            Self::Native { root, .. } => {
                vm.heap.release_root(root);
            }
            Self::Like {
                receiver_root,
                has_root,
                keys_root,
                ..
            } => {
                for root in [receiver_root, has_root, keys_root] {
                    vm.heap.release_root(root);
                }
            }
        }
    }
}

impl Vm {
    /// A new Set holding the `values` a set relation found, in order.
    fn alloc_relation_set(&mut self, values: Vec<Value>) -> Value {
        let hashed: Vec<(Value, u64)> = values
            .into_iter()
            .map(|value| (value, self.same_value_zero_hash(value)))
            .collect();
        let entries = self.heap.set_entries_from_hashed(hashed);
        self.heap
            .alloc_set(Self::empty_object(self.proto.set), entries)
    }

    pub(super) fn set_relation(
        &mut self,
        p: &ResidualProgram,
        native: SetNative,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver_root = self.heap.root(receiver);
        let outcome = (|| {
            self.require_brand(p, receiver, Brand::Set, "Set method")?;
            let other =
                self.get_set_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let mut values = Vec::new();
            let mut value_roots = Vec::new();
            let result =
                self.apply_set_relation(p, native, receiver, &other, &mut values, &mut value_roots);
            other.release(self);
            let result = match result {
                Ok(SetRelationResult::Boolean(value)) => {
                    Ok(if value { Value::TRUE } else { Value::FALSE })
                }
                Ok(SetRelationResult::Set) => Ok(self.alloc_relation_set(values)),
                Err(error) => Err(error),
            };
            for root in value_roots {
                self.heap.release_root(root);
            }
            result
        })();
        self.heap.release_root(receiver_root);
        outcome
    }

    fn for_each_set_snapshot<F>(
        &mut self,
        p: &ResidualProgram,
        set: Value,
        mut visit: F,
    ) -> Result<(), JsError>
    where
        F: FnMut(&mut Self, Value) -> Result<bool, JsError>,
    {
        let values = match self.set_snapshot(set) {
            Some(values) => values,
            None => {
                return Err(self.type_error(p, "Set method called on incompatible receiver".into()));
            }
        };
        for value in values {
            if !visit(self, value)? {
                break;
            }
        }
        Ok(())
    }

    fn for_each_live_set<F>(
        &mut self,
        p: &ResidualProgram,
        set: Value,
        mut visit: F,
    ) -> Result<(), JsError>
    where
        F: FnMut(&mut Self, Value) -> Result<bool, JsError>,
    {
        self.walk_collection(set, |vm, value, _| visit(vm, value))?;
        let _ = p;
        Ok(())
    }

    fn fold_set_record<T, I, F>(
        &mut self,
        p: &ResidualProgram,
        other: &SetRecord,
        initialize: I,
        mut step: F,
    ) -> Result<T, JsError>
    where
        I: FnOnce(&mut Self) -> Result<T, JsError>,
        F: FnMut(&mut Self, T, Value) -> Result<SetRecordStep<T>, JsError>,
    {
        match other {
            SetRecord::Native { set, .. } => {
                let values = self.set_snapshot(*set).unwrap_or_default();
                let mut acc = initialize(self)?;
                for value in values {
                    acc = match step(self, acc, value)? {
                        SetRecordStep::Continue(acc) => acc,
                        SetRecordStep::Stop(acc) => return Ok(acc),
                    };
                }
                Ok(acc)
            }
            SetRecord::Like {
                receiver_root,
                keys_root,
                ..
            } => self.fold_set_like(p, *receiver_root, *keys_root, initialize, step),
        }
    }

    /// Appends `value` to a relation's result unless a SameValueZero-equal value is there: one
    /// probe of the result's hash index, not a scan of the result.
    fn push_set_result(
        &mut self,
        values: &mut Vec<Value>,
        roots: &mut Vec<RootId>,
        index: &mut SetResultIndex,
        value: Value,
    ) {
        let value = if value.as_number().is_some_and(|number| number == 0.0) {
            Value::number(0.0)
        } else {
            value
        };
        let hash = self.same_value_zero_hash(value);
        let slots = index.slots.entry(hash).or_default();
        if slots
            .iter()
            .any(|&slot| self.same_value_zero(values[slot as usize], value))
        {
            return;
        }
        slots.push(values.len() as u32);
        index.removed.grow(values.len() + 1);
        roots.push(self.heap.root(value));
        values.push(value);
    }

    /// Removes the SameValueZero-equal value from a relation's result, by one probe; the list
    /// is compacted once, by `SetResultIndex::compact_into`.
    fn remove_set_result(&self, values: &[Value], index: &mut SetResultIndex, value: Value) {
        let hash = self.same_value_zero_hash(value);
        if let Some(slots) = index.slots.get_mut(&hash)
            && let Some(at) = slots
                .iter()
                .position(|&slot| self.same_value_zero(values[slot as usize], value))
        {
            index.removed.insert(slots.swap_remove(at) as usize);
        }
    }

    /// The size of the receiver set `own`, which must be a Set.
    fn own_set_size(&mut self, p: &ResidualProgram, own: Value) -> Result<f64, JsError> {
        match self.heap.set_entries(own) {
            Some(entries) => Ok(entries.len() as f64),
            None => Err(self.type_error(p, "Set method called on incompatible receiver".into())),
        }
    }

    fn apply_set_relation(
        &mut self,
        p: &ResidualProgram,
        native: SetNative,
        own: Value,
        other: &SetRecord,
        values: &mut Vec<Value>,
        roots: &mut Vec<RootId>,
    ) -> Result<SetRelationResult, JsError> {
        let own_size = self.own_set_size(p, own)?;
        match native {
            SetNative::Difference => self.set_difference(p, own, own_size, other, values, roots),
            SetNative::Intersection => {
                self.set_intersection(p, own, own_size, other, values, roots)
            }
            SetNative::SymmetricDifference => self.set_union(p, own, other, true, values, roots),
            SetNative::Union => self.set_union(p, own, other, false, values, roots),
            SetNative::IsDisjointFrom => self.set_is_disjoint(p, own, own_size, other),
            SetNative::IsSubsetOf => self.set_is_subset(p, own, own_size, other),
            SetNative::IsSupersetOf => self.set_is_superset(p, own, own_size, other),
            SetNative::Add
            | SetNative::Delete
            | SetNative::Clear
            | SetNative::Keys
            | SetNative::Values
            | SetNative::Entries
            | SetNative::ForEach
            | SetNative::SpeciesGetter => Err(JsError("invalid Set relation native".into())),
        }
    }

    /// `own` minus `other`: walks the smaller side, `own` or `other`'s keys.
    fn set_difference(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        own_size: f64,
        other: &SetRecord,
        values: &mut Vec<Value>,
        roots: &mut Vec<RootId>,
    ) -> Result<SetRelationResult, JsError> {
        let mut index = SetResultIndex::default();
        if own_size <= other.size(self) {
            self.for_each_set_snapshot(p, own, |vm, value| {
                if !vm.set_record_has(p, other, value)? {
                    vm.push_set_result(values, roots, &mut index, value);
                }
                Ok(true)
            })?;
        } else {
            for value in self.set_snapshot(own).unwrap_or_default() {
                self.push_set_result(values, roots, &mut index, value);
            }
            self.fold_set_record(
                p,
                other,
                |_| Ok(()),
                |vm, (), value| {
                    vm.remove_set_result(values, &mut index, value);
                    Ok(SetRecordStep::Continue(()))
                },
            )?;
        }
        index.compact_into(values);
        Ok(SetRelationResult::Set)
    }

    /// `own` intersected with `other`: walks the smaller side, `own` or `other`'s keys.
    fn set_intersection(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        own_size: f64,
        other: &SetRecord,
        values: &mut Vec<Value>,
        roots: &mut Vec<RootId>,
    ) -> Result<SetRelationResult, JsError> {
        let mut index = SetResultIndex::default();
        if own_size <= other.size(self) {
            self.for_each_live_set(p, own, |vm, value| {
                if vm.set_record_has(p, other, value)? {
                    vm.push_set_result(values, roots, &mut index, value);
                }
                Ok(true)
            })?;
        } else {
            self.fold_set_record(
                p,
                other,
                |_| Ok(()),
                |vm, (), value| {
                    if vm.set_entry_index(own, value).is_some() {
                        vm.push_set_result(values, roots, &mut index, value);
                    }
                    Ok(SetRecordStep::Continue(()))
                },
            )?;
        }
        Ok(SetRelationResult::Set)
    }

    /// The union of `own` and `other`, or their symmetric difference: `own`'s values first, then
    /// the values `other` adds (a symmetric difference drops those `own` shares).
    fn set_union(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        other: &SetRecord,
        symmetric: bool,
        values: &mut Vec<Value>,
        roots: &mut Vec<RootId>,
    ) -> Result<SetRelationResult, JsError> {
        let (result, result_roots, result_index) = self.fold_set_record(
            p,
            other,
            |vm| Ok(vm.set_union_seed(own)),
            |vm, mut acc, value| {
                vm.set_union_member(own, symmetric, &mut acc, value);
                Ok(SetRecordStep::Continue(acc))
            },
        )?;
        values.extend(result_index.kept(result));
        roots.extend(result_roots);
        Ok(SetRelationResult::Set)
    }

    /// A union's starting result: `own`'s values, each once.
    fn set_union_seed(&mut self, own: Value) -> SetUnionAcc {
        let mut result = Vec::new();
        let mut result_roots = Vec::new();
        let mut result_index = SetResultIndex::default();
        for value in self.set_snapshot(own).unwrap_or_default() {
            self.push_set_result(&mut result, &mut result_roots, &mut result_index, value);
        }
        (result, result_roots, result_index)
    }

    /// Folds one value of `other` into a union's result.
    fn set_union_member(
        &mut self,
        own: Value,
        symmetric: bool,
        acc: &mut SetUnionAcc,
        value: Value,
    ) {
        let (result, result_roots, result_index) = acc;
        let in_own = self.set_entry_index(own, value).is_some();
        if symmetric && in_own {
            self.remove_set_result(result.as_slice(), result_index, value);
        } else if !in_own {
            self.push_set_result(result, result_roots, result_index, value);
        }
    }

    /// Whether `own` and `other` share no value.
    fn set_is_disjoint(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        own_size: f64,
        other: &SetRecord,
    ) -> Result<SetRelationResult, JsError> {
        let disjoint = if own_size <= other.size(self) {
            let mut disjoint = true;
            self.for_each_live_set(p, own, |vm, value| {
                if vm.set_record_has(p, other, value)? {
                    disjoint = false;
                    return Ok(false);
                }
                Ok(true)
            })?;
            disjoint
        } else {
            let found = self.fold_set_record(
                p,
                other,
                |_| Ok(false),
                |vm, _, value| {
                    Ok(if vm.set_entry_index(own, value).is_some() {
                        SetRecordStep::Stop(true)
                    } else {
                        SetRecordStep::Continue(false)
                    })
                },
            )?;
            !found
        };
        Ok(SetRelationResult::Boolean(disjoint))
    }

    /// Whether every value of `own` is in `other`.
    fn set_is_subset(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        own_size: f64,
        other: &SetRecord,
    ) -> Result<SetRelationResult, JsError> {
        if own_size > other.size(self) {
            return Ok(SetRelationResult::Boolean(false));
        }
        let mut is_subset = true;
        self.for_each_live_set(p, own, |vm, value| {
            if !vm.set_record_has(p, other, value)? {
                is_subset = false;
                return Ok(false);
            }
            Ok(true)
        })?;
        Ok(SetRelationResult::Boolean(is_subset))
    }

    /// Whether every value of `other` is in `own`.
    fn set_is_superset(
        &mut self,
        p: &ResidualProgram,
        own: Value,
        own_size: f64,
        other: &SetRecord,
    ) -> Result<SetRelationResult, JsError> {
        if own_size < other.size(self) {
            return Ok(SetRelationResult::Boolean(false));
        }
        let missing = self.fold_set_record(
            p,
            other,
            |_| Ok(false),
            |vm, _, value| {
                Ok(if vm.set_entry_index(own, value).is_some() {
                    SetRecordStep::Continue(false)
                } else {
                    SetRecordStep::Stop(true)
                })
            },
        )?;
        Ok(SetRelationResult::Boolean(!missing))
    }
}
