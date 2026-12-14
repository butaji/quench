//! Set natives of the collection dispatch: the mutators, `forEach`, the iterators and the
//! set-relation methods.

use super::*;

impl Vm {
    fn collection_set_delete(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::Set, "Set.prototype.delete")?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(index) = self.set_entry_index(this, value) else {
            return Ok(Value::FALSE);
        };
        let Some(removed) = self
            .heap
            .with_set_entries_mut(this, |entries| entries.remove(index))
        else {
            return Err(self.type_error(
                p,
                "Set.prototype.delete called on incompatible receiver".into(),
            ));
        };
        if let Some(compaction) = removed {
            self.heap
                .move_collection_iterators(this, |slot| compaction.new_slot(slot));
        }
        Ok(Value::TRUE)
    }

    fn collection_set_mutation(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::SetAdd => {
                if !self.set_add(this, args.first().copied().unwrap_or(Value::UNDEFINED)) {
                    return Err(self.type_error(
                        p,
                        "Set.prototype.add called on incompatible receiver".into(),
                    ));
                }
                Ok(this)
            }
            Native::SetDelete => self.collection_set_delete(p, this, args),
            Native::SetClear => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.clear")?;
                let cleared = self
                    .heap
                    .with_set_entries_mut(this, |entries| entries.clear());
                if cleared.is_none() {
                    return Err(self.type_error(
                        p,
                        "Set.prototype.clear called on incompatible receiver".into(),
                    ));
                }
                self.heap.move_collection_iterators(this, |_| 0);
                Ok(Value::UNDEFINED)
            }
            _ => unreachable!("collection_set_mutation dispatch is exhaustive"),
        }
    }

    /// `Set.prototype.forEach`: calls `args[0]` with each value of the set `this`, in order.
    fn set_for_each(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.require_brand(p, this, Brand::Set, "Set.prototype.forEach")?;
        if !self.is_function(callback) {
            return Err(self.type_error(p, "callback is not callable".into()));
        }
        let this_arg = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.with_prepared_callback(callback, this_arg, |vm, prepared| {
            vm.walk_collection(this, |vm, value, _| {
                vm.call_prepared(p, prepared, &[value, value, this])?;
                Ok(true)
            })
        })?;
        Ok(Value::UNDEFINED)
    }

    fn collection_set_iteration(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::SetKeys | Native::SetValues => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.values")?;
                self.collection_iterator(this, IteratorKind::SetValues)
            }
            Native::SetEntries => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.entries")?;
                self.collection_iterator(this, IteratorKind::SetEntries)
            }
            Native::SetForEach => self.set_for_each(p, this, args),
            Native::SetDifference
            | Native::SetIntersection
            | Native::SetSymmetricDifference
            | Native::SetUnion
            | Native::SetIsDisjointFrom
            | Native::SetIsSubsetOf
            | Native::SetIsSupersetOf => self.set_relation(p, native, this, args),
            Native::SetSpeciesGetter => Ok(this),
            _ => unreachable!("collection_set_iteration dispatch is exhaustive"),
        }
    }

    pub(super) fn collection_set_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::SetAdd | Native::SetDelete | Native::SetClear => {
                self.collection_set_mutation(p, native, this, args)
            }
            Native::SetKeys
            | Native::SetValues
            | Native::SetEntries
            | Native::SetForEach
            | Native::SetDifference
            | Native::SetIntersection
            | Native::SetSymmetricDifference
            | Native::SetUnion
            | Native::SetIsDisjointFrom
            | Native::SetIsSubsetOf
            | Native::SetIsSupersetOf
            | Native::SetSpeciesGetter => self.collection_set_iteration(p, native, this, args),
            _ => unreachable!("collection_set_native dispatch is exhaustive"),
        }
    }
}
