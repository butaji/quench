//! object integrity builtins: prototype chain.

use super::*;

impl Vm {
    /// `[[SetPrototypeOf]]` of the proxy `proxy` with its target `underlying` and `handler`: its trap
    /// is called (or the target asked), and a non-extensible target must end with the prototype.
    fn proxy_set_prototype_of(
        &mut self,
        p: &ResidualProgram,
        proxy: Value,
        underlying: Value,
        handler: Value,
        proto: Value,
    ) -> Result<bool, JsError> {
        self.require_live_proxy(p, handler)?;
        let proxy = self.heap.root(proxy);
        let underlying = self.heap.root(underlying);
        let handler = self.heap.root(handler);
        let proto = self.heap.root(proto);
        let outcome = self.proxy_prototype_set_rooted(p, underlying, handler, proto);
        for root in [proxy, underlying, handler, proto] {
            self.heap.release_root(root);
        }
        outcome
    }

    /// `proxy_set_prototype_of` with the target, handler and prototype rooted.
    fn proxy_prototype_set_rooted(
        &mut self,
        p: &ResidualProgram,
        underlying: crate::heap::RootId,
        handler: crate::heap::RootId,
        proto: crate::heap::RootId,
    ) -> Result<bool, JsError> {
        let atom = self.trap_atom(ProxyTrap::SetPrototypeOf);
        let trap = self.get_property(p, self.heap.root_value(handler).unwrap(), atom)?;
        if trap.is_null() || trap.is_undefined() {
            return self.set_prototype_of(
                p,
                self.heap.root_value(underlying).unwrap(),
                self.heap.root_value(proto).unwrap(),
            );
        }
        if !self.is_function(trap) {
            return Err(self.type_error(p, "proxy setPrototypeOf trap is not callable".into()));
        }
        let result = self.call_value(
            p,
            trap,
            self.heap.root_value(handler).unwrap(),
            &[
                self.heap.root_value(underlying).unwrap(),
                self.heap.root_value(proto).unwrap(),
            ],
        )?;
        if !self.truthy(result) {
            return Ok(false);
        }
        self.check_prototype_set_result(p, underlying, proto)?;
        Ok(true)
    }

    /// The check of a trap's new prototype (rooted `proto`) against the target (rooted `underlying`)
    /// that a trap accepted: a non-extensible target must already have that prototype.
    fn check_prototype_set_result(
        &mut self,
        p: &ResidualProgram,
        underlying: crate::heap::RootId,
        proto: crate::heap::RootId,
    ) -> Result<(), JsError> {
        let extensible =
            self.object_is_extensible(p, &[self.heap.root_value(underlying).unwrap()])?;
        if self.truthy(extensible) {
            return Ok(());
        }
        let current = self.object_get_prototype_of(p, self.heap.root_value(underlying).unwrap())?;
        if !self.same_value(current, self.heap.root_value(proto).unwrap()) {
            return Err(self.type_error(
                p,
                "proxy setPrototypeOf trap changed a non-extensible target".into(),
            ));
        }
        Ok(())
    }

    /// Whether a prototype change of the ordinary `target` keeps its shape. A caller that does not
    /// keep it flushes the caches of the receiver shapes.
    pub(in crate::vm) fn prototype_change_keeps_shape(&self, target: Value) -> bool {
        // An ordinary object answers every property from its shape, and so does a typed array
        // for every key a field cache holds: its exotic own keys are integer indices, never
        // cached, and `length` is an inherited accessor. A function's shape answers all but
        // its restricted keys, which no cache records (`shape_property_lookup_function`).
        // An ordinary object answers every property from its shape; an array's own exotic
        // keys (integer indices and virtual `length`) are excluded from shape-keyed caches by
        // `shape_property_lookup` and `OWN_FIELD_REGISTER`, and `set_proto` re-interns `layout_id`.
        // One-based arrays expose `"length"` as an ordinary property as well.
        self.object_data(target)
            .is_some_and(|data| !data.was_used_as_prototype())
            && (self.heap.ordinary_object(target).is_some()
                || self.heap.array(target).is_some()
                || self.heap.function(target).is_some()
                || self
                    .heap
                    .array(target)
                    .is_some_and(crate::heap::ArrayObject::is_one_based)
                || matches!(self.heap.get(target), Some(Cell::TypedArray { .. })))
    }

    /// Whether the chain from `start` reaches `target`, which a new prototype of `target` may not do.
    /// The walk stops at a Proxy, which answers for its own chain.
    pub(in crate::vm) fn prototype_chain_reaches(&self, start: Value, target: Value) -> bool {
        let mut cursor = start;
        while !cursor.is_null() {
            if self.same_value(cursor, target) {
                return true;
            }
            if matches!(self.heap.get(cursor), Some(Cell::Proxy { .. })) {
                break;
            }
            cursor = self
                .object_data(cursor)
                .map(|object| object.proto())
                .unwrap_or(Value::NULL);
        }
        false
    }

    pub(in crate::vm) fn set_prototype_of(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        proto: Value,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        if let Some(Cell::Proxy {
            target: underlying,
            handler,
            ..
        }) = self.heap.get(target).cloned()
        {
            return self.proxy_set_prototype_of(p, target, underlying, handler, proto);
        }
        if self.is_wasm_gc_object(target) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        let data = self
            .object_data(target)
            .expect("SetPrototypeOf target is an object");
        if self.same_value(data.proto(), proto) {
            return Ok(true);
        }
        if target == self.proto.object || !data.is_extensible() {
            return Ok(false);
        }
        let keeps_shape = self.prototype_change_keeps_shape(target);
        if self.prototype_chain_reaches(proto, target) {
            return Ok(false);
        }
        self.preserve_meta_descriptor_on_proto_change(target);
        self.heap.mark_prototype(proto);
        self.object_data_mut(target)
            .expect("object validated")
            .set_proto(proto);
        self.invalidate_after_prototype_change(target, keeps_shape);
        Ok(true)
    }

    fn preserve_meta_descriptor_on_proto_change(&mut self, target: Value) {
        if let Some(data) = self.object_data(target)
            && data.has_meta_descriptor()
            && !self.atom.meta_hooks.side_descriptors.contains_key(&target)
        {
            let proto = data.proto();
            self.atom.meta_hooks.side_descriptors.insert(target, proto);
        }
    }

    /// Clears the caches that a prototype change of `target` may stale. A change that does not keep
    /// the receiver's shape, as the caches of shape-keyed tiers may not, leaves it dictionary-shaped
    /// and flushes the field and method caches.
    pub(in crate::vm) fn invalidate_after_prototype_change(&mut self, target: Value, keeps_shape: bool) {
        self.invalidate_after_meta_prototype_change(target, keeps_shape, true);
    }

    pub(in crate::vm) fn invalidate_after_meta_prototype_change(
        &mut self,
        target: Value,
        keeps_shape: bool,
        shadows_nil: bool,
    ) {
        // Every cache tier keyed by a receiver shape re-reads the receiver's actual
        // prototype chain and checks each holder's shape (own, holder, inherited, add and
        // method caches), so a prototype change on an ordinary object that no other object
        // inherits from leaves every entry sound and keeps the receiver's shape. An object
        // already serving as a prototype changes the chain of its inheritors, and an exotic
        // receiver must not share an ordinary shape: both keep the conservative dictionary
        // transition and cache flush.
        if !keeps_shape {
            self.mark_object_dictionary(target, DictionaryTrigger::PrototypeUse);
            self.invalidate_field_caches();
            self.invalidate_method_caches();
        }
        if !keeps_shape || self.heap.array(target).is_some() {
            crate::heap::retire_array_storage_proofs();
        }
        self.sync_nil_epoch_after_prototype_change(target, keeps_shape, shadows_nil);
    }

    fn sync_nil_epoch_after_prototype_change(
        &mut self,
        target: Value,
        keeps_shape: bool,
        shadows_nil: bool,
    ) {
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_none()
            || self.atom.meta_hooks.proto_mutated_after_nil
        {
            return;
        }
        let target_is_proto =
            !keeps_shape && self.object_data(target).is_some_and(Object::was_used_as_prototype);
        if target_is_proto && shadows_nil {
            self.note_prototype_mutation_after_nil();
        } else {
            self.atom.meta_hooks.nil_retained_proto_epoch =
                Some(self.heap.prototype_shape_mutations());
        }
    }
}
