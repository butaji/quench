//! VM operations: native calls.

use super::*;

/// The receiver's slots a call roots beyond its arguments: the receiver and a boxed receiver's copy.
const CALL_ROOT_RECEIVER_SLOTS: usize = 2;

impl Vm {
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

    /// Runs `native` by its route (`Vm::resolve_native_route`), the one its first call derived.
    #[inline(always)]
    pub(super) fn call_native_dispatch(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let route = self.native.routes[native as usize];
        route(self, p, native, this, args).expect("a native's route lists it")
    }

    /// The reaction natives of async iteration, by kind.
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
