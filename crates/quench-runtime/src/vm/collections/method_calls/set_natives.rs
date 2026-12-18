//! Set natives of the collection dispatch: the mutators, `forEach`, the iterators and the
//! set-relation methods.

use super::*;

impl Vm {
    fn collection_set_add(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.set_add(this, args.first().copied().unwrap_or(Value::UNDEFINED)) {
            return Err(self.type_error(
                p,
                "Set.prototype.add called on incompatible receiver".into(),
            ));
        }
        Ok(this)
    }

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

    fn collection_set_clear(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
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

    #[cfg_attr(not(stencil_build), inline(never))]
    pub(super) fn collection_set_native(
        &mut self,
        p: &ResidualProgram,
        native: SetNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            SetNative::Add => self.collection_set_add(p, this, args),
            SetNative::Delete => self.collection_set_delete(p, this, args),
            SetNative::Clear => self.collection_set_clear(p, this),
            SetNative::Keys | SetNative::Values => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.values")?;
                self.collection_iterator(this, IteratorKind::SetValues)
            }
            SetNative::Entries => {
                self.require_brand(p, this, Brand::Set, "Set.prototype.entries")?;
                self.collection_iterator(this, IteratorKind::SetEntries)
            }
            SetNative::ForEach => self.set_for_each(p, this, args),
            SetNative::Difference
            | SetNative::Intersection
            | SetNative::SymmetricDifference
            | SetNative::Union
            | SetNative::IsDisjointFrom
            | SetNative::IsSubsetOf
            | SetNative::IsSupersetOf => self.set_relation(p, native, this, args),
            SetNative::SpeciesGetter => Ok(this),
        }
    }
}
