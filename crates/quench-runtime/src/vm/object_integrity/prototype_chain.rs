//! object integrity builtins: prototype chain.

use super::*;

impl Vm {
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
            if handler.is_null() {
                return Err(self.type_error(p, "cannot access a revoked proxy".into()));
            }
            let proxy = self.heap.root(target);
            let underlying = self.heap.root(underlying);
            let handler = self.heap.root(handler);
            let proto = self.heap.root(proto);
            let outcome = (|| {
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
                    return Err(
                        self.type_error(p, "proxy setPrototypeOf trap is not callable".into())
                    );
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
                let extensible =
                    self.object_is_extensible(p, &[self.heap.root_value(underlying).unwrap()])?;
                if !self.truthy(extensible) {
                    let current =
                        self.object_get_prototype_of(p, self.heap.root_value(underlying).unwrap())?;
                    if !self.same_value(current, self.heap.root_value(proto).unwrap()) {
                        return Err(self.type_error(
                            p,
                            "proxy setPrototypeOf trap changed a non-extensible target".into(),
                        ));
                    }
                }
                Ok(true)
            })();
            for root in [proxy, underlying, handler, proto] {
                self.heap.release_root(root);
            }
            return outcome;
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
        if target == self.object_proto || !data.is_extensible() {
            return Ok(false);
        }
        // An ordinary object answers every property from its shape, and so does a typed array
        // for every key a field cache holds: its exotic own keys are integer indices, never
        // cached, and `length` is an inherited accessor. A function's shape answers all but
        // its restricted keys, which no cache records (`shape_property_lookup_function`).
        // Other exotic receivers (an array's `length`, a String object's indices) share shapes
        // with ordinary objects and rely on the dictionary transition below to keep their own
        // cache entries apart. Node gives every new Buffer its prototype this way
        // (`FastBuffer`), and its classes their parent constructors (`Readable` from `Stream`).
        let keeps_shape = !data.was_used_as_prototype()
            && (self.heap.ordinary_object(target).is_some()
                || self.heap.function(target).is_some()
                || matches!(self.heap.get(target), Some(Cell::TypedArray { .. })));
        let mut cursor = proto;
        while !cursor.is_null() {
            if self.same_value(cursor, target) {
                return Ok(false);
            }
            if matches!(self.heap.get(cursor), Some(Cell::Proxy { .. })) {
                break;
            }
            cursor = self
                .object_data(cursor)
                .map(|object| object.proto())
                .unwrap_or(Value::NULL);
        }
        self.heap.mark_prototype(proto);
        self.object_data_mut(target)
            .expect("object validated")
            .set_proto(proto);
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
        Ok(true)
    }
}
