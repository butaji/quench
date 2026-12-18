//! WeakMap, WeakSet, and WeakRef natives of the collection dispatch: membership, get-or-insert, and deref.

use super::*;

impl Vm {
    fn collection_weak_map_set(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
        let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
            return Err(JsError("WeakMap method receiver is not a WeakMap".into()));
        };
        entries.insert((key, value));
        Ok(this)
    }

    fn collection_weak_map_delete(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
        // A value that cannot be held weakly was never added: identity alone decides.
        let key = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
            return Err(JsError("WeakMap method receiver is not a WeakMap".into()));
        };
        Ok(Value::boolean(entries.remove(key)))
    }

    fn collection_weak_set_add(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakSet, "WeakSet method")?;
        let value = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if let Some(Cell::WeakSet { entries, .. }) = self.heap.get_mut(this) {
            entries.insert(value);
        }
        Ok(this)
    }

    fn collection_weak_set_delete(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakSet, "WeakSet method")?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let removed = match self.heap.get_mut(this) {
            Some(Cell::WeakSet { entries, .. }) => entries.remove(value),
            _ => false,
        };
        Ok(Value::boolean(removed))
    }

    pub(super) fn collection_weak_map_get_or_insert(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
        let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if let Some(value) = self.heap.get(this).and_then(|cell| match cell {
            Cell::WeakMap { entries, .. } => entries.get(key),
            _ => None,
        }) {
            return Ok(value);
        }
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
            return Err(self.type_error(p, "WeakMap method called on incompatible receiver".into()));
        };
        entries.insert((key, value));
        Ok(value)
    }

    pub(super) fn collection_weak_map_get_or_insert_computed(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_brand(p, this, Brand::WeakMap, "WeakMap method")?;
        let key = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let callback = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "WeakMap callback must be callable".into()));
        }
        if let Some(value) = self.heap.get(this).and_then(|cell| match cell {
            Cell::WeakMap { entries, .. } => entries.get(key),
            _ => None,
        }) {
            return Ok(value);
        }
        let value = self.call_value(p, callback, Value::UNDEFINED, &[key])?;
        let Some(Cell::WeakMap { entries, .. }) = self.heap.get_mut(this) else {
            return Err(self.type_error(p, "WeakMap method called on incompatible receiver".into()));
        };
        entries.insert((key, value));
        Ok(value)
    }

    fn collection_weak_ref_deref(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let Some(Cell::WeakRef { target, .. }) = self.heap.get(this) else {
            return Err(self.type_error(
                p,
                "WeakRef.prototype.deref called on incompatible receiver".into(),
            ));
        };
        let value = target
            .and_then(|target| self.heap.weak_value(target))
            .unwrap_or(Value::UNDEFINED);
        if !value.is_undefined() {
            self.keep_alive(value);
        }
        Ok(value)
    }

    #[cfg_attr(not(stencil_build), inline(never))]
    pub(super) fn collection_weak_native(
        &mut self,
        p: &ResidualProgram,
        native: WeakNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            WeakNative::MapSet => self.collection_weak_map_set(p, this, args),
            WeakNative::MapDelete => self.collection_weak_map_delete(p, this, args),
            WeakNative::MapGetOrInsert => self.collection_weak_map_get_or_insert(p, this, args),
            WeakNative::MapGetOrInsertComputed => {
                self.collection_weak_map_get_or_insert_computed(p, this, args)
            }
            WeakNative::SetAdd => self.collection_weak_set_add(p, this, args),
            WeakNative::SetDelete => self.collection_weak_set_delete(p, this, args),
            WeakNative::RefDeref => self.collection_weak_ref_deref(p, this),
        }
    }
}
