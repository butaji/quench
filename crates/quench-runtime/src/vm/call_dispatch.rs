//! Calls of JavaScript values through the VM: target resolution, prepared callbacks and user-function bodies.

use super::*;

impl Vm {
    #[inline]
    pub fn call_value(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.call_value_with_target(p, callee, this, args, None)
    }

    pub(in crate::vm) fn call_value_with_target(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
        target: Option<CallTarget>,
    ) -> Result<Value, JsError> {
        // The roots are pushed as a slice: a chained iterator's extend cost a callback from an
        // array method about 60 instructions (`Array.prototype.map`, 1,000-element arrays).
        let start = self.active.call_roots.len();
        self.active
            .call_roots
            .reserve(args.len() + CALL_ROOTS_BESIDE_ARGUMENTS);
        self.active.call_roots.push(callee);
        self.active.call_roots.push(this);
        self.active.call_roots.extend_from_slice(args);
        let result = self.call_value_with_target_inner(p, callee, this, args, target);
        self.active.call_roots.truncate(start);
        result
    }

    /// Runs `body`, a native's loop of calls of `callee` with `this` (array iteration, a sort's
    /// comparisons), with a callback prepared for them (`Vm::call_prepared`): what holds for
    /// every call of the loop is proved once (`CallbackProof`), as JSC's `CachedCall` does.
    /// The native keeps the callee and receiver reachable, as its arguments.
    pub(crate) fn with_prepared_callback<R>(
        &mut self,
        callee: Value,
        this: Value,
        body: impl FnOnce(&mut Self, &mut PreparedCallback) -> R,
    ) -> R {
        let mut prepared = PreparedCallback {
            callee,
            this,
            proof: CallbackProof::First,
        };
        let result = body(self, &mut prepared);
        if let CallbackProof::Lane { roots, lane } = prepared.proof {
            self.finish_lane_callback(lane);
            self.active.prepared_roots.truncate(roots);
        }
        result
    }

    /// `call_value` of a prepared callback with `args`: in the lane that called the native
    /// where the loop's proof holds (`Vm::call_prepared_lane`), else the general call. The
    /// arguments stay rooted for the call, as `call_value` roots them, in the proof's slots,
    /// which hold while they are the innermost call roots.
    pub(crate) fn call_prepared(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match &mut prepared.proof {
            CallbackProof::Lane { roots, lane } => {
                let arguments = *roots + CALL_ROOTS_BESIDE_ARGUMENTS;
                if let Some(result) = self.call_prepared_proof_lane(arguments, lane, args) {
                    return result;
                }
            }
            CallbackProof::First => prepared.proof = CallbackProof::Second,
            CallbackProof::Second => {
                prepared.proof = self.prove_callback(prepared.callee, prepared.this, args);
                if matches!(prepared.proof, CallbackProof::Lane { .. }) {
                    return self.call_prepared(p, prepared, args);
                }
            }
            CallbackProof::General => {}
        }
        if let Some(result) =
            self.call_prepared_native_in_lane(prepared.callee, prepared.this, args)
        {
            return result;
        }
        self.call_value(p, prepared.callee, prepared.this, args)
    }

    /// The lane proof's call: the arguments go in its slots while it is the innermost proof,
    /// whatever call roots the native pushed since (`prepared_roots`).
    pub(in crate::vm) fn call_prepared_proof_lane(
        &mut self,
        arguments: usize,
        lane: &mut engine_types::PreparedLaneCallback,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if args.len() > PREPARED_ARGUMENT_ROOTS
            || self.active.prepared_roots.len() != arguments + PREPARED_ARGUMENT_ROOTS
        {
            return None;
        }
        let slots = &mut self.active.prepared_roots[arguments..arguments + PREPARED_ARGUMENT_ROOTS];
        for (index, slot) in slots.iter_mut().enumerate() {
            *slot = args.get(index).copied().unwrap_or(Value::UNDEFINED);
        }
        self.call_prepared_lane(lane, args)
    }

    /// The proof a loop's second call establishes: the lane proof where the lane that called
    /// the native can run the callee, else `General`. The arguments stay rooted across the
    /// preparation, which can allocate.
    pub(in crate::vm) fn prove_callback(
        &mut self,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> CallbackProof {
        let start = self.active.call_roots.len();
        self.active.call_roots.extend_from_slice(args);
        let lane = self.prepare_lane_callback(callee, this);
        self.active.call_roots.truncate(start);
        match lane {
            Some(lane) => {
                let roots = self.active.prepared_roots.len();
                self.active
                    .prepared_roots
                    .extend_from_slice(&[callee, this]);
                self.active
                    .prepared_roots
                    .extend_from_slice(&[Value::UNDEFINED; PREPARED_ARGUMENT_ROOTS]);
                CallbackProof::Lane { roots, lane }
            }
            None => CallbackProof::General,
        }
    }

    /// A native a lane called runs its user callee in that lane where the lane's own call of it
    /// would, as `call_value_with_target_inner` runs one, without its target resolution first;
    /// the arguments stay rooted as `call_value` roots them.
    pub(in crate::vm) fn call_prepared_native_in_lane(
        &mut self,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if self.lane.native.is_none()
            || !matches!(
                self.heap.function(callee),
                Some(FunctionRecord {
                    kind: FunctionKind::User(..),
                    ..
                })
            )
        {
            return None;
        }
        let start = self.active.call_roots.len();
        self.active.call_roots.extend_from_slice(&[callee, this]);
        self.active.call_roots.extend_from_slice(args);
        let result = self.native_callback_in_lane(callee, this, args);
        self.active.call_roots.truncate(start);
        result
    }

    pub(in crate::vm) fn call_value_from_frame(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.call_value_with_target_inner(p, callee, this, args, None)
    }

    pub(in crate::vm) fn call_value_with_target_from_frame(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
        target: Option<CallTarget>,
    ) -> Result<Value, JsError> {
        // The receiver and arguments remain in the paused caller frame, whose
        // root map is published at this call instruction. A method getter can
        // produce a callee that is not present in that frame, so root it here.
        self.with_call_roots([callee], |vm| {
            vm.call_value_with_target_inner(p, callee, this, args, target)
        })
    }

    pub(in crate::vm) fn call_value_with_target_inner(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
        target: Option<CallTarget>,
    ) -> Result<Value, JsError> {
        if let Some(result) = self.call_beside_lane_deferred(callee, this, args) {
            return result;
        }
        if matches!(self.heap.get(callee), Some(Cell::Proxy { .. })) {
            return self.proxy_call(p, callee, this, args);
        }
        let target = match target {
            Some(target) => target,
            None => match self.resolve_call_target_or_meta_hook(p, callee, args)? {
                Ok(target) => target,
                Err(result) => return Ok(result),
            },
        };
        match target {
            CallTarget::Native(native) => {
                self.profile.call_target(0, args.len());
                // Every caller holds `args`: `call_value_with_target` roots them, and the
                // `_from_frame` calls pass the registers of a frame parked at the call, which
                // the collector scans at the call's liveness, or values their caller roots.
                self.call_native_guarded_arguments_held(p, native, this, args, callee)
            }
            CallTarget::User(program_id, id, env) => {
                self.run_function_body(p, callee, this, args, (program_id, id, env))
            }
        }
    }

    fn resolve_call_target_or_meta_hook(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        args: &[Value],
    ) -> Result<Result<CallTarget, Value>, JsError> {
        match self.call_target(callee) {
            Ok(target) => Ok(Ok(target)),
            Err(error) => {
                if self.atom.meta_hooks.atoms.is_some()
                    && let Some(result) = self.try_call_meta_hook(p, callee, args)
                {
                    return result.map(Err);
                }
                Err(self.type_error(p, error.to_string()))
            }
        }
    }

    /// Guest code observes the frame stack; a native that runs beside activations does not.
    /// A script callee of such a native runs as an activation above them where it can.
    pub(in crate::vm) fn call_beside_lane_deferred(
        &mut self,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if self.lane.deferred.is_none() || self.callee_runs_beside_activations(callee) {
            return None;
        }
        if matches!(
            self.heap.function(callee),
            Some(FunctionRecord {
                kind: FunctionKind::User(..),
                ..
            })
        ) && let Some(result) = self.deferred_callback_in_lane(callee, this, args)
        {
            return Some(result);
        }
        self.materialize_deferred_lane();
        None
    }

    /// Runs a user function's body as `call_value_with_target_inner` does: its program and realm
    /// are active around the call, and a class constructor cannot be called without `new`.
    pub(in crate::vm) fn run_function_body(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        this: Value,
        args: &[Value],
        (program_id, id, env): (ProgramId, u32, Value),
    ) -> Result<Value, JsError> {
        // A native a lane called runs its callee in that lane where the lane's own call
        // of it would.
        if self.lane.native.is_some()
            && let Some(result) = self.native_callback_in_lane(callee, this, args)
        {
            return result;
        }
        let program = self.programs.get(program_id).ok_or_else(|| {
            self.type_error(p, "function belongs to an unavailable program".into())
        })?;
        self.profile_user_target(&program, id, args.len());
        let active_program = self.replace_active_program(program_id);
        let current_global = self.enter_callee_realm(callee);
        let result = self.run_user_body(p, &program, (callee, this, args), (id, env));
        self.restore_active_program(active_program);
        self.switch_realm_global(current_global);
        result
    }

    /// The profile's user targets count general and numeric bodies apart.
    pub(in crate::vm) fn profile_user_target(
        &mut self,
        program: &ResidualProgram,
        id: u32,
        arguments: usize,
    ) {
        let numeric = program
            .function_get(id as usize)
            .is_some_and(|function| function.dispatch == DispatchClass::Numeric);
        self.profile
            .call_target(1 + usize::from(numeric), arguments);
    }

    /// Switches to the realm of `callee`, returning the global it leaves.
    pub(in crate::vm) fn enter_callee_realm(&mut self, callee: Value) -> Value {
        let realm = self
            .heap
            .function(callee)
            .map_or(self.realm.globals, |function| self.record_realm(function));
        self.switch_realm_global(realm)
    }

    /// The body of a user function call in its active program: a class constructor cannot be
    /// called without `new`, unless the construct target names it.
    pub(in crate::vm) fn run_user_body(
        &mut self,
        p: &ResidualProgram,
        program: &Rc<ResidualProgram>,
        (callee, this, args): (Value, Value, &[Value]),
        (id, env): (u32, Value),
    ) -> Result<Value, JsError> {
        let uncallable_class = program
            .function_get(id as usize)
            .is_some_and(|function| function.is_class_constructor)
            && !self
                .call
                .construct_target
                .is_some_and(|target| target.callee == callee);
        if uncallable_class {
            return Err(self.type_error(p, "class constructor cannot be called without new".into()));
        }
        self.call_user_maybe_async(
            program,
            id,
            env,
            this,
            args,
            CallContext::user_function(id, callee),
        )
    }

    /// Counts collections; see `Heap::collection_epoch`.
    #[inline]
    pub(crate) fn collection_epoch(&self) -> u64 {
        self.heap.collection_epoch()
    }

    pub fn with_call_roots<R>(
        &mut self,
        values: impl IntoIterator<Item = Value>,
        call: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let start = self.active.call_roots.len();
        self.active.call_roots.extend(values);
        let result = call(self);
        self.active.call_roots.truncate(start);
        result
    }

    pub(super) fn call_user_for_construct(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        args: &[Value],
    ) -> Result<(Value, Value), JsError> {
        let (program_id, id, env, realm) = match self.heap.function(callee) {
            Some(record) => match record.kind {
                FunctionKind::User(program_id, id) => {
                    (program_id, id, record.env, self.record_realm(record))
                }
                FunctionKind::Native(_) => {
                    return Err(self.type_error(p, "constructor is not a user function".into()));
                }
            },
            None => return Err(self.type_error(p, "constructor is not a user function".into())),
        };
        let program = self.programs.get(program_id).ok_or_else(|| {
            self.type_error(p, "function belongs to an unavailable program".into())
        })?;
        let previous_program = self.replace_active_program(program_id);
        let previous_global = self.switch_realm_global(realm);
        let outcome = self.call_user_construct_frame(
            &program,
            id,
            env,
            args,
            CallContext::user_function(id, callee),
        );
        self.set_active_program(previous_program);
        self.switch_realm_global(previous_global);
        match outcome? {
            FrameOutcome::ConstructComplete { value, this } => Ok((value, this)),
            _ => Err(JsError(
                "constructor activation did not complete synchronously".into(),
            )),
        }
    }
}
