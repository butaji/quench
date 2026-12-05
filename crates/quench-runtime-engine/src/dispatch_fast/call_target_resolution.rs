//! Call target resolution: resolving a call site to the target body it runs in the lane.

use super::*;

#[quench_macros::ext(DispatchFastCallTargets)]
impl Vm {
    /// `resolve_script_call_target`, deriving the callee's view at once where `now`: an
    /// activation recovery makes (`body_inlined_activation_in_lane`) for a callee whose runs
    /// all ran inlined, so none counted toward its view (`call_derives_in_lane`).
    #[inline(never)]
    pub(crate) fn resolve_call_target_in_lane(
        &mut self,
        code: &ResidualProgram,
        callee: Value,
        now: bool,
    ) -> Option<ScriptCallTarget> {
        callee.heap_index()?;
        let (program, function, env) = self.user_target_in_lane(callee)?;
        // Only plain closures' functions are known (`remember_target`): a hit needs no class or admission.
        if program == self.active_program
            && let Some(known) = self.lane_stack.function_target(program, function, false)
        {
            let target = self.closure_target(code, program, callee, env, known)?;
            self.lane_stack
                .remember_script_target(target, self.heap_reads().memory_policy());
            return Some(target);
        }
        let numeric = self.numeric_body(program, function);
        // A callee of another program runs its own residual, which the program store keeps
        // alive with the program for the lane run; a closure of a program the lane admits,
        // plain or numeric, activates across programs.
        let cross = program != self.active_program;
        let code: &ResidualProgram = if cross {
            // SAFETY: as above; no program is installed or retired while a call resolves.
            let callee_code = unsafe { &*std::ptr::from_ref(self.programs.residual(program)?) };
            if !self.admits_in_lane(program, callee_code) {
                return None;
            }
            callee_code
        } else {
            code
        };
        // The JavaScript tier enters a frameless activation at its prologue as it enters a
        // frame (`tier_prologue_in_lane`), so a function it may claim is cached like any other.
        if function == quench_runtime::vm::ROOT_FUNCTION_ID {
            return None;
        }
        // A numeric body's target differs from its plain closures' (below), so only plain
        // closures share their function's.
        if !numeric && let Some(known) = self.lane_stack.function_target(program, function, cross) {
            let target = self.closure_target(code, program, callee, env, known)?;
            let policy = self.heap_reads().memory_policy();
            if cross {
                self.lane_stack.remember_cross_target(target, policy);
            } else {
                self.lane_stack.remember_script_target(target, policy);
            }
            return Some(target);
        }
        if !(if now {
            self.call_derives_in_lane(program, function, true)
        } else {
            self.call_may_derive_in_lane(program, function)
        }) {
            return None;
        }
        let body = code.function_get(function as usize)?;
        let plan = body.call_plan(code);
        // An arrow binds the `this` of its environment, found once here: one still
        // uninitialized (before `super()`) leaves its calls to the general path, uncached.
        let lexical_this = if body.is_arrow {
            let this = self.captured_lexical_this(env);
            if this.is_some_and(Value::is_deleted) {
                return None;
            }
            Some(this)
        } else {
            None
        };
        // A numeric body's own frame constructs nothing in place
        // (`LaneContext::script_constructs`), which its activation would inherit from the
        // caller, so only one that constructs nothing runs frameless; its other records are
        // the lane's, with or without a frame.
        // An environment body runs in an environment activation where every local and
        // closure record of its view reads one (`LaneView::environment_window`).
        // A settling call is a plain call of the running program, under a host that observes no
        // promise lifecycle; an async body whose locals and closures ride a window settles from
        // an environment activation (`settles_in_environment`).
        let (may_settle, settles_in_environment) =
            self.settling_calls(body, &plan, cross || numeric);
        let environment = !plan.registers_only
            && (plan.environment_activation || settles_in_environment)
            && !numeric
            && self
                .view_any_in_lane(program, function)
                .is_some_and(|view| unsafe { &*view }.environment_window.is_some());
        let settles_in_environment = settles_in_environment && environment;
        // A non-suspending async body of the running program activates for its plain calls,
        // whose promise its return settles (`CallEntry::Settles`); across programs, or under a
        // host that observes promise lifecycles, its calls take a frame.
        let settles = (plan.settles_in_loop || settles_in_environment) && may_settle;
        // A non-suspending async body runs in registers only as a settling activation.
        let registers_only = plan.registers_only && (settles || !plan.settles_in_loop);
        // Across programs a construction leaves its calls a frame.
        let view = if !(registers_only || environment)
            || numeric
                && body
                    .code
                    .iter()
                    .any(|packed| quench_runtime::staged::constructs(body.widened(*packed).op()))
        {
            None
        } else {
            self.view_any_in_lane(program, function)
        };
        let Some(view) = view else {
            // The function needs a frame, which the target records so its calls take one
            // without resolving it again.
            let target = ScriptCallTarget {
                callee,
                admission: self.lane_stack.target_admission(program),
                function,
                env,
                entry: CallEntry::Frame,
                ..EMPTY_SCRIPT_CALL_TARGET
            };
            self.remember_target(target, numeric, cross);
            return Some(target);
        };
        let tier_may_claim = self.js_tier_may_claim(code, program, function);
        // SAFETY: the program store keeps a derived view alive with its program.
        let shape = *unsafe { &*view }.target_body.get_or_init(|| {
            let constructs = Self::inline_constructible(body);
            // A class constructor's calls throw on the general path, so they take a
            // frame; only its constructions activate frameless (`script_construct_miss`).
            let entry = body_entry(body, &code.constants);
            // SAFETY: the program store keeps a derived view alive with its program.
            unsafe { &*view }.entry.set_facts(
                quench_runtime::staged::call::CellFacts::of_function(
                    body.registers,
                    body.params,
                    entry_fill(code, body),
                    entry == CallEntry::Activates && !environment,
                ),
            );
            TargetBody {
                entry,
                constructs,
                initializes: constructs && body.only_initializes_this_fields(&code.constants),
                leaf: (entry == CallEntry::Activates)
                    .then(|| leaf_body(body, code, |atom| self.is_private_name(atom)))
                    .flatten()
                    // The claim is a fact of the body (`js_tier_may_claim`): it holds for the view.
                    .filter(|_| !tier_may_claim)
                    // SAFETY: the program store keeps a derived view alive with its program.
                    .inspect(|&form| unsafe { &*view }.specialize_leaf_returns(form)),
            }
        });
        // An environment activation (`environment`, whose view has a window layout) claims as any other: its body
        // reads its locals through the window (`window_bodies::body_locals`).
        if !settles
            && self.claims_across(cross)
            && !body.rest
            // A `keeps_arguments` target activates in the keeping form, whose window no body
            // run reads yet: its rows lower (`ArgumentsLength`, `ArgumentGet`), the entry does
            // not (lane-bodies claim for keeping activations).
            && !plan.keeps_arguments
            && shape.entry == CallEntry::Activates
            && tier_may_claim
            // SAFETY: as below.
            && (!self.programs.js_jit_lane_methods_enabled() || unsafe { &*view }.tier_unclaimed_in_lane())
        {
            // SAFETY: the program store keeps a derived view alive with its program.
            unsafe { &*view }.claim_for_tier(
                tier_prologue_row(),
                function,
                body.params,
                !body.is_arrow,
            );
        }
        let capture = self.target_capture(code, program, env);
        let target = ScriptCallTarget {
            callee,
            admission: self.lane_stack.target_admission(program),
            function,
            env,
            view,
            registers: body.registers,
            // An environment activation's window also holds its environment, its locals and
            // the values passed, at most one per parameter.
            room: u16::try_from(fill_room::<SCRIPT_FILL_BLOCK>(
                usize::from(body.registers)
                    + if environment {
                        usize::from(WINDOW_LOCALS)
                            + usize::from(body.locals)
                            + usize::from(body.params)
                    } else {
                        0
                    },
            ))
            .ok()?,
            params: body.params,
            this_binding: match lexical_this {
                Some(Some(_)) => ThisBinding::Lexical,
                Some(None) => ThisBinding::CallerReceiver,
                None if body.strict => ThisBinding::Strict,
                None => ThisBinding::Sloppy,
            },
            lexical_this: match lexical_this {
                Some(this) => this.unwrap_or(Value::UNDEFINED),
                None if body.strict => Value::UNDEFINED,
                None => self.realm.globals,
            },
            // A construction activates in place (`activate_in_lane`), which gathers no rest, and
            // completes across programs as a call does (`Completion::CrossConstructs`); a
            // forwarding one runs its program's keeping construction
            // (`construct_keeping_activation_in_lane`), which another program's caller does not.
            // An environment activation's window has no record to hold the `new.target` an arrow reads.
            forms: u8::from(
                shape.constructs
                    && !(environment && body.activation_bindings_observable(code))
                    && !settles
                    && !body.rest
                    && !(cross && plan.keeps_arguments),
            ) * TARGET_CONSTRUCTS
                | u8::from(shape.initializes && !environment && !settles && !cross && !body.rest)
                    * TARGET_INITIALIZES
                | u8::from(
                    body.rest
                        && (plan.keeps_arguments
                            || plan.legacy_reflection
                            || (lexical_this.is_none() && !body.strict)),
                ) * TARGET_GATHERS_KEEPING
                | u8::from(body.rest_view()) * TARGET_REST_VIEW
                | u8::from(
                    lexical_this.is_some() && body.arrow_reads_implicit_bindings(code, function),
                ) * TARGET_READS_IMPLICIT
                | u8::from(settles_in_environment) * TARGET_SETTLES_IN_ENVIRONMENT,
            fill: u8::try_from(code.entry_fill(body)).unwrap_or(u8::MAX),
            // A read target answers its call through the callee's own field sites, which
            // only its program's caches index.
            entry: target_entry(body, &plan, &shape, (settles, environment, cross)),
            capture,
            forwarded_method: match (plan.forwards_arguments && shape.constructs)
                .then(|| body.forwarded_this_method(&code.constants))
                .flatten()
            {
                Some(method) => self.lane_stack.forwarded_method_index(method),
                None => NO_FORWARDED_METHOD,
            },
        };
        self.remember_target(target, numeric, cross);
        Some(target)
    }

    /// Whether a callee of another program (where `cross`) may take the tier prologue: a lane
    /// body runs in its own program's context, which the activation enters first.
    fn claims_across(&self, cross: bool) -> bool {
        !cross || self.programs.js_jit_lane_methods_enabled()
    }

    /// Record a resolved `target`, also as its function's unless its closure is numeric; a
    /// `cross` one among the other programs' targets.
    fn remember_target(&mut self, target: ScriptCallTarget, numeric: bool, cross: bool) {
        let policy = self.heap_reads().memory_policy();
        if numeric {
            // A numeric body's target is its closure's, held per callee: another program's in
            // the cross-program set, which its callers activate across programs.
            if cross {
                self.lane_stack.remember_cross_target(target, policy);
            } else {
                self.lane_stack.remember_script_target(target, policy);
            }
        } else {
            self.lane_stack
                .remember_function_target(target, cross, policy);
        }
    }

    /// The capture slots a frameless target whose closure has environment `env` reads
    /// (`ScriptCallTarget::capture`), tagged `CAPTURE_STORES` when they admit every store,
    /// whose barrier this takes once.
    pub(crate) fn target_capture(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        env: Value,
    ) -> *const usize {
        // A frameless activation's function has no environment of its own: its depth-0
        // captures are the closure environment's dense slots (`Vm::environment_capture_slots`),
        // read here with the facts the store tag needs from the same cell.
        let Some(quench_runtime::tier_surface::EnvironmentRecord {
            function,
            slots,
            scope,
            ..
        }) = self.heap_reads().environment(env)
        else {
            return std::ptr::null();
        };
        // A root environment's slot may project a global var, a global lexical binding or an
        // import, which reads go through; one whose every slot is the binding (a strict
        // eval's) is read as any other.
        if *function == u32::MAX
            || (*function == quench_runtime::vm::ROOT_FUNCTION_ID
                && (scope.program() != Some(program.raw())
                    || !self.programs.root_slots_are_bindings(program)))
        {
            return std::ptr::null();
        }
        let Some(capture) = slots.dense_storage() else {
            return std::ptr::null();
        };
        if quench_runtime::vm::environment::direct_store_owner(code, program, *function, scope)
            .is_some_and(quench_runtime::vm::environment::owner_admits_every_direct_store)
        {
            self.write_barrier(env);
            return capture.map_addr(|address| address | CAPTURE_STORES);
        }
        capture
    }
}
