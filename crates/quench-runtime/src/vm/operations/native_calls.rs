//! VM operations: native calls.

use super::*;

/// The receiver's slots a call roots beyond its arguments: the receiver and a boxed receiver's copy.
const CALL_ROOT_RECEIVER_SLOTS: usize = 2;

/// The name of the weak collection a `WeakCalled` native constructs (`WeakRef` for any other).
fn weak_constructor_name(native: Native) -> &'static str {
    match native {
        Native::WeakMap => "WeakMap",
        Native::WeakSet => "WeakSet",
        _ => "WeakRef",
    }
}

impl Vm {
    #[inline(always)]
    pub(in crate::vm) fn record_binary_value_path(
        &mut self,
        operator: u32,
        left: Value,
        right: Value,
        path: crate::profile::BinaryValuePath,
    ) {
        #[cfg(feature = "profile-aggregate")]
        self.profile.binary_value_path(
            operator as usize,
            left.profile_kind(),
            right.profile_kind(),
            path,
        );
        #[cfg(not(feature = "profile-aggregate"))]
        let _ = (operator, left, right, path);
    }

    /// `native` called with `this` and `args`, rooting both for the native's run: the entry
    /// for callers whose arguments nothing else holds (the embedding API, host callbacks,
    /// natives calling natives, tests).
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn call_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.call_native_rooting::<true>(p, native, this, args)
    }

    /// `call_native` whose caller keeps every value of `args` reachable for the native's whole
    /// run, so only the receiver is rooted here: a frame parked at the call (`pc_is_resume`),
    /// which the collector scans at the call's own liveness (`Frame::source_instruction_pc`),
    /// holding them in its argument registers, or a caller that roots them itself
    /// (`call_value`, `spread_call`, a job's roots). The receiver stays rooted: a method
    /// site's receiver may be a value its path loaded (`CallThisMethod`), held by no register.
    #[inline(always)]
    pub(in crate::vm) fn call_native_arguments_held(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.call_native_rooting::<false>(p, native, this, args)
    }

    #[inline(always)]
    pub(super) fn call_native_rooting<const ROOT_ARGUMENTS: bool>(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.check_execution_interrupt()?;
        crate::clock::note_step();
        let prev_gen = self.call.return_gen;
        // A Number-only unary Math call neither allocates nor enters guest code. Its
        // ignored receiver and trailing arguments need no roots on that path.
        let result = if let Some(value) = native
            .is_math_function()
            .then(|| super::super::number::math_unary_call(native, args))
            .flatten()
        {
            Ok(value)
        } else {
            self.call_native_rooted::<ROOT_ARGUMENTS>(p, native, this, args)
        };
        if result.is_ok() && self.call.return_gen == prev_gen && self.call.last_return_count != 1 {
            self.clear_extra_returns_cold();
        }
        // String natives make text on demand; charge it before the caller's next safepoint.
        self.heap.charge_materialized_text();
        if native.searches_regexps() {
            return self.regexp_search_outcome(result);
        }
        result
    }

    /// Runs `native` with its receiver, and its arguments unless the caller holds them, rooted for
    /// the run: the values may be a copy only this call holds.
    fn call_native_rooted<const ROOT_ARGUMENTS: bool>(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The receiver, and the arguments unless the caller holds them
        // (`call_native_arguments_held`), are rooted for the native's run: the values may
        // be a copy only this call holds. Pushed as a slice: the chained iterator's extend
        // cost each call a callback per value (`call_value_with_target`).
        let start = self.active.call_roots.len();
        if ROOT_ARGUMENTS {
            self.active
                .call_roots
                .reserve(args.len() + CALL_ROOT_RECEIVER_SLOTS);
            self.active.call_roots.push(this);
            self.active.call_roots.extend_from_slice(args);
        } else {
            self.active.call_roots.push(this);
        }
        let result = self
            .string_method_receiver(p, native, this)
            .and_then(|receiver| {
                if receiver != this {
                    // A boxed receiver only this call holds.
                    self.active.call_roots.push(receiver);
                }
                self.call_native_dispatch(p, native, receiver, args)
            });
        self.active.call_roots.truncate(start);
        result
    }

    /// The family whose entry runs `native` (`NativeFamily`): the native alone decides it, so
    /// each native's is derived once, on its first call, and read after.
    #[inline(always)]
    pub(super) fn native_family_of(&mut self, native: Native) -> NativeFamily {
        let index = native as usize;
        if let Some(&family) = self.native.families.get(index)
            && family != NativeFamily::Unresolved
        {
            return family;
        }
        self.resolve_native_family(native)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn resolve_native_family(&mut self, native: Native) -> NativeFamily {
        let family = Self::native_family(native);
        let index = native as usize;
        if self.native.families.len() <= index {
            self.native
                .families
                .resize(index + 1, NativeFamily::Unresolved);
        }
        self.native.families[index] = family;
        family
    }

    #[inline(always)]
    pub(super) fn call_native_dispatch(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let family = self.native_family_of(native);
        match family {
            NativeFamily::WasmExport => self.call_wasm_exported_function(p, args),
            NativeFamily::Generator => self.generator_prototype_method(p, native, this, args),
            NativeFamily::ArrayCallback => self.array_callback_native(p, native, this, args),
            NativeFamily::StringHtml => self
                .string_html_method(p, native, this, args)
                .expect("an HTML method's family is its own"),
            NativeFamily::Finalization => {
                self.call_finalization_registry_native(p, native, this, args)
            }
            NativeFamily::Disposal => self.call_disposal_native(p, native, this, args),
            NativeFamily::Collection => self.call_collection_native(p, native, this, args),
            #[cfg(feature = "wasm")]
            NativeFamily::WasmJs => self.call_wasm_js_routed(p, native, this, args),
            #[cfg(not(feature = "wasm"))]
            NativeFamily::WasmJs => {
                Err(self.type_error(p, "WebAssembly is unavailable in this build".into()))
            }
            _ => self.call_native_dispatch_constructors(p, native, family, this, args),
        }
    }

    /// The families `call_native_dispatch` routes after its first group: the constructors that
    /// reject a call without `new`, and the typed, atomic and promise families.
    fn call_native_dispatch_constructors(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        family: NativeFamily,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match family {
            NativeFamily::ShadowRealm => self.shadow_realm_native(p, native, this, args),
            NativeFamily::ShadowRealmCalled => {
                Err(self.type_error(p, "ShadowRealm constructor requires 'new'".into()))
            }
            NativeFamily::WeakCalled => {
                let constructor = weak_constructor_name(native);
                Err(self.type_error(p, format!("Constructor {constructor} requires 'new'")))
            }
            NativeFamily::TypedArray => self
                .maybe_call_typed_array_native(p, native, this, args)
                .expect("a typed array method's family is its own"),
            NativeFamily::TypedArrayCalled => {
                Err(self.type_error(p, "typed array constructor requires new".into()))
            }
            NativeFamily::Atomics => self.atomics_native(p, native, args),
            NativeFamily::Test262Agent => self.call_test262_agent(p, args),
            NativeFamily::BigInt => self.bigint_native(p, native, this, args),
            NativeFamily::Promise => self.call_promise_native(p, native, this, args),
            _ => self.call_native_dispatch_tail(p, native, family, this, args),
        }
    }

    /// The families `call_native_dispatch_constructors` leaves: async reactions, object statics,
    /// lazy data properties, proxy revocation, data views, and the table natives no family claims.
    fn call_native_dispatch_tail(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        family: NativeFamily,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match family {
            NativeFamily::AsyncReaction => self.call_async_iteration_reaction(p, native, args),
            NativeFamily::ObjectStatic => self.call_object_native(p, native, args),
            NativeFamily::LazyDataProperty => self.lazy_data_property_access(p, this, args),
            NativeFamily::ProxyRevoke => {
                let callee = self
                    .active_native_callable()
                    .ok_or_else(|| JsError("proxy revoke requires an active callee".into()))?;
                self.proxy_revoke(callee)
            }
            NativeFamily::DataView => self.data_view_native(p, native, this, args),
            _ => self.call_native_table(p, native, this, args),
        }
    }

    /// The reaction natives of async iteration (`NativeFamily::AsyncReaction`), by kind.
    pub(super) fn call_async_iteration_reaction(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::AsyncFromSyncValue => self.async_from_sync_value(args),
            Native::AsyncFromSyncValueRejected => self.async_from_sync_value_rejected(p, args),
            Native::AsyncGeneratorReturnFulfilled => self.async_generator_return_fulfilled(p, args),
            Native::AsyncGeneratorReturnRejected => self.async_generator_return_rejected(p, args),
            _ => self.async_generator_delegate_return_start(p, args),
        }
    }
}
