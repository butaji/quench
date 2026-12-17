//! Native calls a promise job or lane makes: guarded native calls, the native activation and its environment.

use super::*;

impl Vm {
    /// The native call of `native` under its activation. `LANE` false runs it under a
    /// `StackGuard`; `LANE` true runs it within the bounds the lane read
    /// at its entry (`LaneStack::native_stack`) in place of a guard's thread-local enter and drop,
    /// and past them the guard decides, as before. `ROOT_ARGUMENTS` false holds the arguments to
    /// the caller (`call_value` roots them, or a lane's frame parked at the call holds them), so
    /// the native roots only its receiver (`call_native_rooting`).
    pub fn call_native_activated<const LANE: bool, const ROOT_ARGUMENTS: bool>(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        callee: Value,
    ) -> Result<Value, JsError> {
        let lane_stack = LANE.then_some(self.lane_stack.native_stack);
        self.native_activation_within(native, callee, lane_stack, |vm| {
            vm.call_native_rooting::<ROOT_ARGUMENTS>(p, native, this, args)
        })
    }

    /// The realm the native `callee` runs in: a realm's own natives run in that realm; a native
    /// shared by every realm runs in its caller's, which is the realm whose objects it builds.
    pub fn native_realm(&self, callee: Value) -> Value {
        match self.heap.function(callee) {
            Some(record)
                if self.record_realm(record) == self.realm.globals
                    || !self.is_shared_native(callee) =>
            {
                self.record_realm(record)
            }
            _ => self.realm.globals,
        }
    }

    /// `as_native_activation` with its stack check: a `StackGuard` (`None`), or the compare of
    /// bounds a lane read at its entry (`Some`, `Vm::call_native_activated`), which enters no
    /// transition of its own.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn native_activation_within<R>(
        &mut self,
        native: Native,
        callee: Value,
        lane_stack: Option<crate::stack::StackLimit>,
        body: impl FnOnce(&mut Self) -> Result<R, JsError>,
    ) -> Result<R, JsError> {
        let previous_global = self.switch_realm_global(self.native_realm(callee));
        let boundary = self.native_call_boundary(native);
        self.push_host_frame(callee, Value::UNDEFINED, self.frames.len(), boundary);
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
            Native::Eval if self.eval.direct => super::activation::NativeCallBoundary::Forward,
            _ => super::activation::NativeCallBoundary::Opaque,
        }
    }

    /// `call_value(method, receiver, args)` of the protocol method a String method found
    /// (`@@match`, `@@replace`, `@@search` or `@@split`), whose receiver and arguments the
    /// caller roots. A RegExp builtin of the running realm runs as `call_native_activated`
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
        self.push_host_frame(
            method,
            Value::UNDEFINED,
            self.frames.len(),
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
        self.heap.charge_materialized_text();
        result
    }

    /// The RegExp builtin of the running realm that a protocol method names, if it is one.
    fn regexp_protocol_native(&self, method: Value) -> Option<Native> {
        let record = self.heap.function(method)?;
        match record.kind() {
            FunctionKind::Native(native) if self.record_realm(record) == self.realm.globals
                && matches!(
                    native,
                    Native::RegExpSymbolMatch
                        | Native::RegExpSymbolReplace
                        | Native::RegExpSymbolSearch
                        | Native::RegExpSymbolSplit
                ) =>
            {
                Some(native)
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

    /// The native function `kind`. `realm` `None` is the current realm's shared instance
    /// (`native_value`, cached; every such caller passes a null `env`). `Some(realm)` allocates
    /// a fresh function holding `env`, in `realm`.
    pub fn native_in(&mut self, kind: Native, env: Value, realm: Option<Value>) -> Value {
        let Some(realm) = realm else {
            return self.native_value(kind);
        };
        if !env.is_null() {
            let anonymous_length = match kind {
                Native::PromiseResolve | Native::PromiseReject | Native::PromiseAggregateJob => {
                    Some(1.0)
                }
                Native::PromiseCapabilityExecutor | Native::ProxyRevoke => native_length(kind),
                _ => None,
            };
            if let Some(length) = anonymous_length {
                return self.native_with_info(kind, env, realm, length, None);
            }
        }
        let prototype = self.realm_function_prototype(realm);
        // A native with length alone shares the first transition of a
        // named closure. Publish its record only after the slot is filled.
        let object = match native_length(kind) {
            None => Self::empty_object(prototype),
            Some(length) => {
                let shape = self.function_length_shape();
                let (storage, inline) =
                    self.heap.initial_object_storage(shape, &[Value::number(length)], true);
                self.heap.object_with_storage(prototype, storage, inline)
            }
        };
        self.alloc_function_in(FunctionRecord::new(object, FunctionKind::Native(kind), env), realm)
    }

    /// `native_in` named `name`: a native whose length is known is built with its final
    /// `length`, `name` layout in one step, as a method row's function is
    /// (`prepare_native_method`), not given `name` by a second shape transition and storage move.
    pub(in crate::vm) fn named_native_in(
        &mut self,
        kind: Native,
        env: Value,
        realm: Option<Value>,
        name: &str,
    ) -> Result<Value, JsError> {
        let built = match (realm, native_length(kind)) {
            (Some(realm), Some(length)) => {
                let atom = self.intern_atom(name);
                Some(self.native_with_info(kind, env, realm, length, Some(atom)))
            }
            (None, Some(length)) if self.native.table.get(kind).is_none() => {
                let atom = self.intern_atom(name);
                Some(self.create_builtin(kind, None, Some((atom, length))))
            }
            _ => None,
        };
        if let Some(function) = built {
            return Ok(function);
        }
        let function = self.native_in(kind, env, realm);
        self.set_builtin_function_name(function, name)?;
        Ok(function)
    }

    /// Defines `function`'s `length` as a native function's: read-only, not enumerable.
    pub(in crate::vm) fn define_native_length(&mut self, function: Value, length: f64) {
        let atom = self.atom.length;
        let _ = self.set_property_with_attributes(
            function,
            atom,
            Value::number(length),
            PropertyAttributes::READ_ONLY,
        );
    }

    /// The environment of the innermost running native, or `None` when that native has none.
    pub fn active_native_env(&self) -> Option<Value> {
        let callee = self.active_native_callable()?;
        match self.heap.function(callee) {
            Some(record) if !record.env.is_null() => Some(record.env),
            _ => None,
        }
    }
}
