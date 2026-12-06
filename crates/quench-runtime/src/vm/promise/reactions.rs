//! Promise reactions: `then` and resolution in lanes, and `catch`, `try` and `finally`.

use super::*;

impl Vm {
    pub(in crate::vm) fn promise_for_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        self.promise_resolve_for_constructor(p, self.intrinsic_promise_constructor(), value)
    }

    /// `Promise.prototype.then` of a receiver whose species steps provably answer the
    /// intrinsic `%Promise%` without running guest code (`promise_species_intrinsic`), made
    /// without a frame for the lane: the reaction promise and `perform_promise_then`, as
    /// `promise_then`'s intrinsic arm makes them. `None` leaves any other receiver, an
    /// impure species read, or a lifecycle-observing host, whose hooks run guest code, to
    /// the general call.
    pub fn promise_then_in_lane(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        on_fulfilled: Value,
        on_rejected: Value,
    ) -> Option<Value> {
        if self.core.host.observes_promise_lifecycle()
            || !self.is_promise(promise)
            || !self.promise_species_intrinsic(promise)
        {
            return None;
        }
        // Nothing below runs guest code or collects, so the receiver and handlers stay
        // live in the caller's registers, as `new_array_in_lane`'s arguments do.
        let next = self.promise_object_with_parent(None).ok()?;
        self.perform_promise_then(p, promise, on_fulfilled, on_rejected, next);
        Some(next)
    }

    /// `Promise.resolve` of the intrinsic `%Promise%` receiver whose steps provably observe
    /// nothing: a promise whose `constructor` reads as plain data to the receiver is
    /// returned as is; any other value resolves a fresh promise as `promise_resolve_value`
    /// resolves one, where its `then` also reads as plain data — fulfilled directly when
    /// that `then` is not callable, else through the thenable job the general path would
    /// enqueue. `None` leaves an impure read or a lifecycle-observing host to the general
    /// call.
    pub fn promise_resolve_in_lane(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        value: Value,
    ) -> Option<Value> {
        if self.core.host.observes_promise_lifecycle()
            || receiver != self.intrinsic_promise_constructor()
        {
            return None;
        }
        if self.is_promise(value) {
            return self
                .promise_constructor_is_intrinsic(value, receiver)
                .then_some(value);
        }
        let then = self.plain_resolution_then(value)?;
        let promise = self.promise_object_with_parent(None).ok()?;
        self.resolve_fresh_promise_plainly(p, promise, value, then)
            .then_some(promise)
    }

    /// The `then` `promise_resolve_value` would read from a resolution `value`, where the read
    /// observes nothing: `undefined` for a non-object, else its plain-data `then`
    /// (`plain_named_load`). `None` where the read could run guest code.
    pub fn plain_resolution_then(&mut self, value: Value) -> Option<Value> {
        if self.object_data(value).is_none() {
            return Some(Value::UNDEFINED);
        }
        if let Some(then) = self.memoized_resolution_then(value) {
            return Some(then);
        }
        let then_atom = self.atom_state.runtime_atoms.then;
        let then = self.plain_named_load(value, then_atom)?;
        self.remember_resolution_then(value, then);
        Some(then)
    }

    /// The `then` a resolution reads from promise `value` (`PromiseThenMemo`), where the memo
    /// holds for it: one layout compare, its watch's flag and a cell's instead of the read.
    #[inline(always)]
    fn memoized_resolution_then(&self, value: Value) -> Option<Value> {
        let memo = self.shape_proofs.promise_then_memo.borrow();
        let memo = memo.as_ref()?;
        let object = &self.core.heap.promise(value)?.object;
        (object.layout_id() == memo.layout
            && memo.watch.is_published()
            && memo.cell.holds()
            && memo.realm == self.core.realm.globals)
            .then_some(memo.then)
    }

    /// Remembers `then`, which a plain read of promise `value` found inherited as data
    /// (`plain_named_load`): its prototype becomes a watched prototype whose value writes
    /// retire the memo's watch. Any other value, an own `then` or no prototype records
    /// nothing.
    #[cold]
    #[inline(never)]
    fn remember_resolution_then(&mut self, value: Value, then: Value) {
        let key = PropertyKey::string(self.atom_state.runtime_atoms.then);
        let Some(record) = self.core.heap.promise(value) else {
            return;
        };
        let (layout, shape, prototype) = (
            record.object.layout_id(),
            record.object.shape(),
            record.object.proto(),
        );
        // The read found `then` on the prototype itself: the receiver has none of its own.
        if record.object.has_side_descriptors()
            || !self.is_function(then)
            || self.property_shape_slot(shape, key).is_some()
        {
            return;
        }
        self.core.heap.mark_prototype(prototype);
        if let Some(memo) = self.inherited_then_memo(prototype, key, layout, then) {
            self.shape_proofs.promise_then_memo.replace(Some(memo));
        }
    }

    /// The memo that remembers `then`, a value a promise of layout `layout` inherits from
    /// `prototype` as watched data. `None` where the holder publishes no watch for it.
    fn inherited_then_memo(
        &mut self,
        prototype: Value,
        key: PropertyKey,
        layout: u32,
        then: Value,
    ) -> Option<PromiseThenMemo> {
        let holder = self.core.heap.object(prototype)?;
        if holder.has_side_descriptors()
            || holder.watched_subject().is_none()
            || self.property_shape_slot(holder.shape(), key).is_none()
        {
            return None;
        }
        let watch = crate::heap::watch_prototype_values(holder.exact_shape())?;
        let cell = self.chain_cell(prototype, 1)?;
        Some(PromiseThenMemo {
            layout,
            watch,
            cell,
            realm: self.core.realm.globals,
            then,
        })
    }

    /// `promise_resolve_value` of a promise no one has observed yet, with the `then`
    /// `plain_resolution_then` read from `value`, under a host that observes no promise
    /// lifecycle: a callable `then` enqueues the thenable job, anything else fulfills the
    /// promise, whose lack of reactions enqueues nothing. Neither runs guest code. `false`
    /// when the promise is no promise record.
    pub(in crate::vm) fn resolve_fresh_promise_plainly(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
        value: Value,
        then: Value,
    ) -> bool {
        debug_assert!(!self.core.host.observes_promise_lifecycle());
        if self.is_function(then) {
            let execution_context = self.core.host.capture_job_context(None);
            self.core
                .realm
                .jobs
                .push_back(super::PendingJob::Thenable(ThenableJob {
                    realm: self.core.realm.globals,
                    then,
                    thenable: value,
                    promise,
                    execution_context: execution_context.into(),
                }));
            return true;
        }
        self.promise_settle(p, promise, PromiseState::Fulfilled, value)
            .is_ok()
    }

    fn finally_handler_function(
        &mut self,
        handler: Value,
        constructor: Value,
        original_rejected: bool,
    ) -> Value {
        let function = self.native_with_env(Native::PromiseFinallyHandler, Value::UNDEFINED);
        self.core.realm.promise.finally_handler_callbacks.insert(
            function,
            FinallyHandlerCallback {
                handler,
                constructor,
                original_rejected,
            },
        );
        function
    }

    fn finally_continuation_function(&mut self, original_rejected: bool, original: Value) -> Value {
        let function =
            self.native_with_env(Native::PromiseFinallyContinuationHandler, Value::UNDEFINED);
        self.core
            .realm
            .promise
            .finally_continuation_callbacks
            .insert(
                function,
                FinallyContinuationCallback {
                    original_rejected,
                    original,
                },
            );
        function
    }

    pub(in crate::vm) fn promise_finally_handler(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let function = self
            .active_native_callable()
            .ok_or_else(|| JsError("Promise finally handler without callback".into()))?;
        let callback = *self
            .realm
            .promise
            .finally_handler_callbacks
            .get(&function)
            .ok_or_else(|| JsError("stale Promise finally handler".into()))?;
        let original = args.first().copied().unwrap_or(Value::UNDEFINED);
        let cleanup = self.call_value(p, callback.handler, Value::UNDEFINED, &[])?;
        let promise = self.promise_resolve_for_constructor(p, callback.constructor, cleanup)?;
        let then_atom = self.atom_state.runtime_atoms.then;
        let then = self.get_property(p, promise, then_atom)?;
        if !self.is_function(then) {
            return Err(self.type_error(p, "Promise cleanup then is not callable".into()));
        }
        let continuation = self.finally_continuation_function(callback.original_rejected, original);
        self.call_value(p, then, promise, &[continuation])
    }

    pub(in crate::vm) fn promise_finally_continuation_handler(
        &mut self,
        _p: &ResidualProgram,
        _args: &[Value],
    ) -> Result<Value, JsError> {
        let function = self
            .active_native_callable()
            .ok_or_else(|| JsError("Promise finally continuation without callback".into()))?;
        let callback = *self
            .realm
            .promise
            .finally_continuation_callbacks
            .get(&function)
            .ok_or_else(|| JsError("stale Promise finally continuation".into()))?;
        if callback.original_rejected {
            return Err(JsError::thrown(
                callback.original,
                "Promise was rejected before finally".into(),
            ));
        }
        Ok(callback.original)
    }

    pub(in crate::vm) fn promise_catch(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if receiver.is_null() || receiver.is_undefined() {
            return Err(
                self.type_error(p, "Promise.prototype.catch called on nullish value".into())
            );
        }
        let then_atom = self.atom_state.runtime_atoms.then;
        let then = self.get_property(p, receiver, then_atom)?;
        if !self.is_function(then) {
            return Err(self.type_error(p, "Promise.prototype.catch then is not callable".into()));
        }
        self.call_value(
            p,
            then,
            receiver,
            &[
                Value::UNDEFINED,
                args.first().copied().unwrap_or(Value::UNDEFINED),
            ],
        )
    }

    pub(in crate::vm) fn promise_try(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_constructable(constructor) {
            return Err(self.type_error(p, "Promise.try receiver is not a constructor".into()));
        }
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.type_error(p, "Promise.try callback is not callable".into()));
        }
        let callback_root = self.core.heap.root(callback);
        let argument_roots = args
            .iter()
            .skip(1)
            .map(|argument| self.core.heap.root(*argument))
            .collect::<Vec<_>>();
        let outcome =
            self.settle_try_capability(p, constructor, callback, callback_root, &argument_roots);
        self.core.heap.release_root(callback_root);
        for root in argument_roots {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// Calls the rooted `callback` with the rooted arguments, and settles a fresh capability of
    /// `constructor` with the outcome: its resolve for a value, its reject for a thrown reason.
    fn settle_try_capability(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        callback: Value,
        callback_root: RootId,
        argument_roots: &[RootId],
    ) -> Result<Value, JsError> {
        let (promise, resolve, reject) = self.new_promise_capability(p, constructor)?;
        let promise_root = self.core.heap.root(promise);
        let resolve_root = self.core.heap.root(resolve);
        let reject_root = self.core.heap.root(reject);
        let callback = self.core.heap.root_value(callback_root).unwrap_or(callback);
        let callback_args = argument_roots
            .iter()
            .map(|root| self.core.heap.root_value(*root).unwrap_or(Value::UNDEFINED))
            .collect::<Vec<_>>();
        let call_result = self.call_value(p, callback, Value::UNDEFINED, &callback_args);
        let settlement =
            self.settle_try_result(p, call_result, resolve, resolve_root, reject, reject_root);
        self.core.heap.release_root(promise_root);
        self.core.heap.release_root(resolve_root);
        self.core.heap.release_root(reject_root);
        settlement?;
        Ok(promise)
    }

    /// Resolves or rejects a `Promise.try` capability from the callback's outcome, read through
    /// the roots of its resolving functions.
    fn settle_try_result(
        &mut self,
        p: &ResidualProgram,
        call_result: Result<Value, JsError>,
        resolve: Value,
        resolve_root: RootId,
        reject: Value,
        reject_root: RootId,
    ) -> Result<Value, JsError> {
        match call_result {
            Ok(value) => {
                let value_root = self.core.heap.root(value);
                let resolve = self.core.heap.root_value(resolve_root).unwrap_or(resolve);
                let value = self.core.heap.root_value(value_root).unwrap_or(value);
                let result = self.call_value(p, resolve, Value::UNDEFINED, &[value]);
                self.core.heap.release_root(value_root);
                result
            }
            Err(error) => {
                let reason = error.thrown_value().unwrap_or(Value::UNDEFINED);
                let reason_root = self.core.heap.root(reason);
                let reject = self.core.heap.root_value(reject_root).unwrap_or(reject);
                let reason = self.core.heap.root_value(reason_root).unwrap_or(reason);
                let result = self.call_value(p, reject, Value::UNDEFINED, &[reason]);
                self.core.heap.release_root(reason_root);
                result
            }
        }
    }

    pub(in crate::vm) fn promise_finally(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_object_like(receiver) {
            return Err(self.type_error(p, "Promise.prototype.finally requires an object".into()));
        }
        let receiver = self.core.heap.root(receiver);
        let handler = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let mut constructor_root = None;
        let mut then_root = None;
        let outcome = (|| {
            let source = self.core.heap.root_value(receiver).unwrap();
            let constructor = self.promise_species_constructor(p, source)?;
            constructor_root = Some(self.core.heap.root(constructor));
            let then = self.finally_then(p, receiver)?;
            then_root = Some(self.core.heap.root(then));
            let handler_value = self.core.heap.root_value(handler).unwrap();
            // Callbacks cannot escape before invocation. Register them only
            // after lookup succeeds, so a throwing getter retains no handler.
            let callbacks =
                self.finally_callbacks(handler, handler_value, constructor_root.unwrap());
            let source = self.core.heap.root_value(receiver).unwrap();
            let then = self.core.heap.root_value(then_root.unwrap()).unwrap();
            self.call_value(p, then, source, &callbacks)
        })();
        for root in [constructor_root, then_root].into_iter().flatten() {
            self.core.heap.release_root(root);
        }
        self.core.heap.release_root(receiver);
        self.core.heap.release_root(handler);
        outcome
    }

    /// The `then` a `finally` call reads from its receiver, which must be callable.
    fn finally_then(&mut self, p: &ResidualProgram, receiver: RootId) -> Result<Value, JsError> {
        let then_atom = self.atom_state.runtime_atoms.then;
        let source = self.core.heap.root_value(receiver).unwrap();
        let then = self.get_property(p, source, then_atom)?;
        if !self.is_function(then) {
            return Err(self.type_error(p, "Promise.prototype.finally then is not callable".into()));
        }
        Ok(then)
    }

    /// The two callbacks a `finally` call hands `then`: fresh handler functions for a callable
    /// `handler`, else the handler value itself for both settlements.
    fn finally_callbacks(
        &mut self,
        handler: RootId,
        handler_value: Value,
        constructor: RootId,
    ) -> [Value; 2] {
        if !self.is_function(handler_value) {
            return [handler_value, handler_value];
        }
        [false, true].map(|rejected| {
            let handler = self.core.heap.root_value(handler).unwrap();
            let constructor = self.core.heap.root_value(constructor).unwrap();
            self.finally_handler_function(handler, constructor, rejected)
        })
    }
}
