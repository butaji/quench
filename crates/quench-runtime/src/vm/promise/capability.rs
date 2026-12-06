//! Promise construction: the intrinsic, a promise object, its resolving functions and capabilities.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_promise(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let prototype = self.object();
        let native_promise = self.native_value(Native::Promise);
        self.install_promise_for_realm(program, native_promise, prototype, None)
    }

    pub(in crate::vm) fn install_promise_for_realm(
        &mut self,
        program: &ResidualProgram,
        promise: Value,
        prototype: Value,
        method_realm: Option<Value>,
    ) -> Result<(), JsError> {
        let global = method_realm.unwrap_or(self.realm.globals);
        self.realm
            .intrinsics
            .promise_constructors
            .insert(global, promise);
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Promise), prototype);
        self.note_realm_promise(global, promise, prototype);
        self.set_builtin_function_name(promise, "Promise")?;
        self.set_builtin_value_named(promise, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            promise,
            property_key::PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_value_named(prototype, "constructor", promise)?;
        self.install_rows_in_realm(
            program,
            prototype,
            super::native_rows::Holder::PromisePrototype,
            method_realm,
        )?;
        self.install_builtin_to_string_tag(prototype, "Promise")?;
        self.install_rows_in_realm(
            program,
            promise,
            super::native_rows::Holder::PromiseConstructor,
            method_realm,
        )?;
        self.install_species(promise, |vm| {
            vm.realm_native_value(Native::PromiseSpeciesGetter, global, method_realm.is_none())
        })?;
        self.set_builtin_value_named(global, "Promise", promise)
    }

    pub fn promise_object(&mut self) -> Result<Value, JsError> {
        self.promise_object_with_parent(None)
    }

    pub(in crate::vm) fn promise_object_with_parent(
        &mut self,
        parent: Option<HostExecutionContext>,
    ) -> Result<Value, JsError> {
        // The active realm's `%Promise.prototype%`, null before its `Promise` is installed, as
        // the intrinsics table's absent entry read (`Vm::note_realm_promise`).
        let prototype = self.promise_proto;
        let host_context = if self.host.observes_promise_lifecycle() {
            self.host.create_promise_context(parent)
        } else {
            None
        };
        let promise = self.heap.alloc_promise(crate::heap::PromiseCell {
            object: Self::empty_object(prototype),
            record: PromiseRecord::pending(host_context.into()),
        });
        if let Some(identity) = host_context {
            let mut context = crate::NativeContext::new(self);
            let resource = context.scoped_value(promise);
            (context.host_statics().initialize_promise)(&mut context, resource, identity)
                .map_err(|error| context.finish_error(error))?;
        }
        Ok(promise)
    }

    pub(in crate::vm) fn construct_promise(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let executor = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(executor) {
            return Err(self.type_error(p, "Promise resolver is not a function".into()));
        }
        let promise = self.promise_object()?;
        let (resolve, reject) = self.promise_resolving_functions(promise);
        if let Err(error) = self.call_value(p, executor, Value::UNDEFINED, &[resolve, reject]) {
            let reason = error.thrown_value().unwrap_or(Value::UNDEFINED);
            self.call_value(p, reject, Value::UNDEFINED, &[reason])?;
        }
        Ok(promise)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn promise_resolving_functions(&mut self, promise: Value) -> (Value, Value) {
        let state = self.heap.alloc(Cell::PromiseResolvingState {
            promise,
            already_resolved: false,
        });
        (
            self.native_with_env(Native::PromiseResolve, state),
            self.native_with_env(Native::PromiseReject, state),
        )
    }

    fn take_promise_resolving_promise(
        &mut self,
        p: &ResidualProgram,
        state: Value,
    ) -> Result<Option<Value>, JsError> {
        let Some(Cell::PromiseResolvingState {
            promise,
            already_resolved,
        }) = self.heap.get_mut(state)
        else {
            return Err(self.type_error(p, "invalid Promise resolver state".into()));
        };
        if *already_resolved {
            return Ok(None);
        }
        *already_resolved = true;
        Ok(Some(*promise))
    }

    fn promise_with_resolvers(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let (promise, resolve, reject) = self.new_promise_capability(p, constructor)?;
        let result = self.object();
        self.set_named(p, result, "promise", promise)?;
        self.set_named(p, result, "resolve", resolve)?;
        self.set_named(p, result, "reject", reject)?;
        Ok(result)
    }

    pub(in crate::vm) fn new_promise_capability(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<(Value, Value, Value), JsError> {
        // The realm's %Promise% runs no guest code (its `prototype` is fixed, its executor
        // internal): the capability is a fresh promise and its resolving functions.
        if constructor == self.intrinsic_promise_constructor() {
            let promise = self.promise_object()?;
            let (resolve, reject) = self.promise_resolving_functions(promise);
            return Ok((promise, resolve, reject));
        }
        if !self.is_constructable(constructor) {
            return Err(self.type_error(
                p,
                "Promise.withResolvers receiver is not a constructor".into(),
            ));
        }
        let state = self.object();
        let resolve_atom = self.intern_atom(PROMISE_CAPABILITY_RESOLVE);
        let reject_atom = self.intern_atom(PROMISE_CAPABILITY_REJECT);
        self.set_property(state, resolve_atom, Value::UNDEFINED)?;
        self.set_property(state, reject_atom, Value::UNDEFINED)?;
        let executor = self.native_with_env(Native::PromiseCapabilityExecutor, state);
        let promise = self.construct_value(p, constructor, &[executor])?;
        let resolve = self
            .own_property(state, resolve_atom)
            .filter(|value| self.is_function(*value))
            .ok_or_else(|| {
                self.type_error(p, "Promise capability resolve is not callable".into())
            })?;
        let reject = self
            .own_property(state, reject_atom)
            .filter(|value| self.is_function(*value))
            .ok_or_else(|| {
                self.type_error(p, "Promise capability reject is not callable".into())
            })?;
        Ok((promise, resolve, reject))
    }

    fn promise_capability_executor(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let state = self
            .active_native_env()
            .ok_or_else(|| self.type_error(p, "invalid Promise capability executor".into()))?;
        let resolve_atom = self.intern_atom(PROMISE_CAPABILITY_RESOLVE);
        let reject_atom = self.intern_atom(PROMISE_CAPABILITY_REJECT);
        if self
            .own_property(state, resolve_atom)
            .is_some_and(|value| !value.is_undefined())
            || self
                .own_property(state, reject_atom)
                .is_some_and(|value| !value.is_undefined())
        {
            return Err(self.type_error(p, "Promise capability executor was already called".into()));
        }
        let resolve = args.first().copied().unwrap_or(Value::UNDEFINED);
        let reject = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        self.set_property(state, resolve_atom, resolve)?;
        self.set_property(state, reject_atom, reject)?;
        Ok(Value::UNDEFINED)
    }

    pub(in crate::vm) fn call_promise_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::DynamicImport => self.dynamic_import(p, args),
            Native::AbstractModuleSource => {
                Err(self.type_error(p, "AbstractModuleSource cannot be called".into()))
            }
            Native::Promise => Err(JsError(
                "Promise constructor must be called with new".into(),
            )),
            Native::PromiseWithResolvers => self.promise_with_resolvers(p, this),
            Native::PromiseCapabilityExecutor => self.promise_capability_executor(p, args),
            Native::PromiseSpeciesGetter => Ok(this),
            Native::PromiseResolve => {
                if let Some(state) = self.active_native_env() {
                    let Some(promise) = self.take_promise_resolving_promise(p, state)? else {
                        return Ok(Value::UNDEFINED);
                    };
                    self.promise_resolve_value(
                        p,
                        promise,
                        args.first().copied().unwrap_or(Value::UNDEFINED),
                    )?;
                    Ok(Value::UNDEFINED)
                } else {
                    if !self.is_constructable(this) {
                        return Err(self.type_error(
                            p,
                            "Promise.resolve receiver is not a constructor".into(),
                        ));
                    }
                    self.promise_resolve_for_constructor(
                        p,
                        this,
                        args.first().copied().unwrap_or(Value::UNDEFINED),
                    )
                }
            }
            Native::PromiseReject => {
                if let Some(state) = self.active_native_env() {
                    let Some(promise) = self.take_promise_resolving_promise(p, state)? else {
                        return Ok(Value::UNDEFINED);
                    };
                    self.promise_settle(
                        p,
                        promise,
                        PromiseState::Rejected,
                        args.first().copied().unwrap_or(Value::UNDEFINED),
                    )?;
                    Ok(Value::UNDEFINED)
                } else {
                    let (promise, _, reject) = self.new_promise_capability(p, this)?;
                    self.call_value(
                        p,
                        reject,
                        Value::UNDEFINED,
                        &[args.first().copied().unwrap_or(Value::UNDEFINED)],
                    )?;
                    Ok(promise)
                }
            }
            Native::PromiseTry => self.promise_try(p, this, args),
            Native::PromiseThen => self.promise_then(
                p,
                this,
                args.first().copied().unwrap_or(Value::UNDEFINED),
                args.get(1).copied().unwrap_or(Value::UNDEFINED),
            ),
            Native::PromiseCatch => self.promise_catch(p, this, args),
            Native::PromiseFinally => self.promise_finally(p, this, args),
            Native::PromiseFinallyHandler => self.promise_finally_handler(p, args),
            Native::PromiseFinallyContinuationHandler => {
                self.promise_finally_continuation_handler(p, args)
            }
            Native::PromiseAll => self.promise_aggregate(p, this, args, AggregateMode::All),
            Native::PromiseAllKeyed => {
                self.promise_aggregate(p, this, args, AggregateMode::AllKeyed)
            }
            Native::PromiseRace => self.promise_aggregate(p, this, args, AggregateMode::Race),
            Native::PromiseAllSettled => {
                self.promise_aggregate(p, this, args, AggregateMode::AllSettled)
            }
            Native::PromiseAllSettledKeyed => {
                self.promise_aggregate(p, this, args, AggregateMode::AllSettledKeyed)
            }
            Native::PromiseAny => self.promise_aggregate(p, this, args, AggregateMode::Any),
            Native::PromiseAggregateJob => {
                self.promise_aggregate_job(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            Native::ArrayFromAsyncFulfilled | Native::ArrayFromAsyncRejected => self
                .array_from_async_reaction(
                    p,
                    native == Native::ArrayFromAsyncFulfilled,
                    args.first().copied().unwrap_or(Value::UNDEFINED),
                ),
            Native::AsyncGeneratorDelegateFulfilled => self.async_generator_delegate_fulfilled(
                p,
                this,
                args.first().copied().unwrap_or(Value::UNDEFINED),
            ),
            Native::AsyncGeneratorDelegateRejected => self.async_generator_delegate_rejected(
                p,
                this,
                args.first().copied().unwrap_or(Value::UNDEFINED),
            ),
            _ => unreachable!(),
        }
    }
}
