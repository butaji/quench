//! Native calls a promise job or lane makes: guarded native calls, the native activation and its environment.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn call_native_guarded(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        callee: Value,
    ) -> Result<Value, JsError> {
        self.as_native_activation(native, callee, |vm| vm.call_native(p, native, this, args))
    }

    /// `call_native_guarded` of `Vm::call_value_with_target_inner`, whose callers hold the
    /// arguments for the call (`call_value` roots them; the `_from_frame` calls' frame is parked
    /// at the call, which the collector scans at the call's liveness), so the native roots only
    /// its receiver (`call_native_arguments_held`).
    pub(in crate::vm) fn call_native_guarded_arguments_held(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        callee: Value,
    ) -> Result<Value, JsError> {
        self.as_native_activation(native, callee, |vm| {
            vm.call_native_arguments_held(p, native, this, args)
        })
    }

    /// `call_native_guarded` of a lane's native call: its stack depth is the compare of the
    /// bounds the lane read at its entry (`LaneStack::native_stack`) in place of a
    /// `StackGuard`'s thread-local enter and drop; past them the guard decides, as before.
    pub fn call_native_from_lane(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        callee: Value,
    ) -> Result<Value, JsError> {
        let limit = self.lanes.lane_stack.native_stack;
        self.native_activation_within(native, callee, Some(limit), |vm| {
            vm.call_native(p, native, this, args)
        })
    }

    /// `call_native_from_lane` of a call whose `args` are its call record's window in the
    /// running function's registers (`dispatch_fast::arguments_in_window`): the frame
    /// parked at the call (the lane's own, or the one its activation becomes, before any
    /// collection) holds them live at the call's pc, so only the receiver is rooted.
    pub fn call_native_from_lane_arguments_held(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        callee: Value,
    ) -> Result<Value, JsError> {
        let limit = self.lanes.lane_stack.native_stack;
        self.native_activation_within(native, callee, Some(limit), |vm| {
            vm.call_native_arguments_held(p, native, this, args)
        })
    }

    /// Runs `body` as the native `callee` of kind `native` runs: in its realm, under its
    /// native activation, which stack traces and `caller` read, and its stack guard.
    pub(in crate::vm) fn as_native_activation<R>(
        &mut self,
        native: Native,
        callee: Value,
        body: impl FnOnce(&mut Self) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        self.native_activation_within(native, callee, None, body)
    }

    /// `as_native_activation` with its stack check: a `StackGuard` (`None`), or the compare of
    /// bounds a lane read at its entry (`Some`, `Vm::call_native_from_lane`), which enters no
    /// transition of its own.
    #[inline(always)]
    fn native_activation_within<R>(
        &mut self,
        native: Native,
        callee: Value,
        lane_stack: Option<crate::stack::StackLimit>,
        body: impl FnOnce(&mut Self) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        let realm = self.native_activation_realm(callee);
        let previous_global = self.switch_realm_global(realm);
        let boundary = self.native_call_boundary(native);
        self.push_host_frame(
            callee,
            Value::UNDEFINED,
            self.call_stack.frames.len(),
            boundary,
        );
        let result = (|| {
            // Within the lane's bounds the call needs no guard of its own; outside them (or
            // with no bounds read yet, `StackLimit::CLOSED`) the guard decides, raising its
            // RangeError where the budget is spent.
            let _stack = match lane_stack {
                Some(limit) if limit.admits() => None,
                _ => Some(self.enter_stack()?),
            };
            body(self)
        })();
        self.pop_host_frame();
        self.switch_realm_global(previous_global);
        result
    }

    /// The realm a native `callee` runs in: a realm's own natives run in that realm, and a
    /// native shared by every realm runs in its caller's, which is the realm whose objects it
    /// builds.
    #[inline]
    fn native_activation_realm(&self, callee: Value) -> Value {
        match self.core.heap.function(callee) {
            Some(record)
                if self.record_realm(record) == self.core.realm.globals
                    || !self.is_shared_native(callee) =>
            {
                self.record_realm(record)
            }
            _ => self.core.realm.globals,
        }
    }

    /// The boundary a native call of kind `native` presents to stack traces: the natives that
    /// forward their caller's arguments, and a direct `eval`, pass the caller's frames through;
    /// any other native is opaque.
    #[inline]
    fn native_call_boundary(&self, native: Native) -> super::activation::NativeCallBoundary {
        match native {
            Native::FunctionCall
            | Native::FunctionApply
            | Native::FunctionBoundCall
            | Native::ReflectApply
            | Native::ReflectConstruct => super::activation::NativeCallBoundary::Forward,
            Native::Eval if self.program_state.direct_eval => {
                super::activation::NativeCallBoundary::Forward
            }
            _ => super::activation::NativeCallBoundary::Opaque,
        }
    }

    /// `call_value(method, receiver, args)` of the protocol method a String method found
    /// (`@@match`, `@@replace`, `@@search` or `@@split`), whose receiver and arguments the
    /// caller roots. A RegExp builtin of the running realm runs as `call_native_guarded`
    /// runs it, under its native activation and stack guard, but straight into its body:
    /// its receiver needs no String conversion and the general call's dispatch decides
    /// nothing more for it. Any other method takes the general call.
    pub(in crate::vm) fn call_protocol_method(
        &mut self,
        p: &ResidualProgram,
        method: Value,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(native) = self.regexp_protocol_native(method) else {
            return self.call_value(p, method, receiver, args);
        };
        self.core.profile.call_target(0, args.len());
        self.push_host_frame(
            method,
            Value::UNDEFINED,
            self.call_stack.frames.len(),
            super::activation::NativeCallBoundary::Opaque,
        );
        let result = (|| {
            let _stack = self.enter_stack()?;
            self.check_execution_interrupt()?;
            self.with_call_roots([method], |vm| {
                vm.regexp_protocol_call(p, native, receiver, args)
            })
        })();
        self.pop_host_frame();
        // String natives make text on demand; charge it before the caller's next safepoint.
        self.core.heap.charge_materialized_text();
        result
    }

    /// The RegExp builtin of the running realm that a protocol method names, if it is one.
    fn regexp_protocol_native(&self, method: Value) -> Option<Native> {
        match self.core.heap.function(method) {
            Some(
                record @ FunctionRecord {
                    kind: FunctionKind::Native(native),
                    ..
                },
            ) if self.record_realm(record) == self.core.realm.globals
                && matches!(
                    native,
                    Native::RegExpSymbolMatch
                        | Native::RegExpSymbolReplace
                        | Native::RegExpSymbolSearch
                        | Native::RegExpSymbolSplit
                ) =>
            {
                Some(*native)
            }
            _ => None,
        }
    }

    fn regexp_protocol_call(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::RegExpSymbolMatch => self.regexp_symbol_match(p, receiver, args),
            Native::RegExpSymbolReplace => self.regexp_symbol_replace(p, receiver, args),
            Native::RegExpSymbolSearch => self.regexp_symbol_search(p, receiver, args),
            _ => self.regexp_symbol_split(p, receiver, args),
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn native_with_env(&mut self, kind: Native, env: Value) -> Value {
        self.native_with_realm(kind, env, self.core.realm.globals)
    }

    pub fn native_with_realm(&mut self, kind: Native, env: Value, realm: Value) -> Value {
        let promise_resolver = !env.is_null()
            && matches!(
                kind,
                Native::PromiseResolve | Native::PromiseReject | Native::PromiseAggregateJob
            );
        let function_prototype = self.realm_function_prototype(realm);
        // Every promise makes two resolving functions, whose own `length` (1) and `name` ("")
        // reach the shape the first one's adds recorded: the next ones are made finished there.
        if promise_resolver && let Some(shape) = self.shape_state.resolver_function_shape {
            return self.finished_resolver_function(kind, env, realm, function_prototype, shape);
        }
        let function = self.alloc_function_in(
            FunctionRecord {
                object: Self::empty_object(function_prototype),
                kind: FunctionKind::Native(kind),
                env,
            },
            realm,
        );
        self.define_native_function_attributes(function, kind, env, promise_resolver);
        if promise_resolver {
            self.shape_state.resolver_function_shape = self
                .object_data(function)
                .map(crate::heap::Object::shape)
                .filter(|&shape| !self.shape_is_dictionary(shape));
        }
        function
    }

    fn finished_resolver_function(
        &mut self,
        kind: Native,
        env: Value,
        realm: Value,
        function_prototype: Value,
        shape: u32,
    ) -> Value {
        let name = self.atom_string(self.atom_state.runtime_atoms.empty);
        let object = self.finished_closure_object(
            function_prototype,
            shape,
            [Value::number(1.0), name],
            None,
        );
        self.alloc_function_in(
            FunctionRecord {
                object,
                kind: FunctionKind::Native(kind),
                env,
            },
            realm,
        )
    }

    /// The `length` and `name` a native function of kind `kind` carries; a promise resolver, an
    /// anonymous capability executor and an anonymous proxy revoker have an empty `name`.
    fn define_native_function_attributes(
        &mut self,
        function: Value,
        kind: Native,
        env: Value,
        promise_resolver: bool,
    ) {
        let anonymous_capability_executor =
            !env.is_null() && kind == Native::PromiseCapabilityExecutor;
        let anonymous_proxy_revoke = !env.is_null() && kind == Native::ProxyRevoke;
        let length = promise_resolver
            .then_some(1.0)
            .or_else(|| native_length(kind));
        if let Some(length) = length {
            self.define_native_length(function, length);
        }
        if promise_resolver || anonymous_capability_executor || anonymous_proxy_revoke {
            self.define_native_empty_name(function);
        }
    }

    /// Defines `function`'s `length` as a native function's: read-only, not enumerable.
    pub(in crate::vm) fn define_native_length(&mut self, function: Value, length: f64) {
        let atom = self.atom_state.length_atom;
        let _ = self.set_property_with_attributes(
            function,
            atom,
            Value::number(length),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }

    fn define_native_empty_name(&mut self, function: Value) {
        let atom = self.atom_state.runtime_atoms.name;
        let empty_name = self.atom_string(self.atom_state.runtime_atoms.empty);
        let _ = self.set_property_with_attributes(
            function,
            atom,
            empty_name,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
    }

    pub(in crate::vm) fn active_native_env(&self) -> Option<Value> {
        let callee = self.active_native_callable()?;
        match self.core.heap.function(callee) {
            Some(FunctionRecord { env, .. }) if !env.is_null() => Some(*env),
            _ => None,
        }
    }
}
