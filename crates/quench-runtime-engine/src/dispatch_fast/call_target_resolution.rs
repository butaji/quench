//! Call target resolution: resolving a call site to the target body it runs in the lane.

use super::*;
use quench_runtime::vm::environment::environment_admits_every_direct_store;

#[path = "call_target_resolution/forms.rs"]
mod forms;

use forms::{call_forms, this_binding, window_room};

/// The callee a call site resolves: its program, function and closure environment, whether its body
/// is numeric, and whether it belongs to another program than the active one (`cross`).
#[derive(Clone, Copy)]
pub(super) struct CallSite {
    callee: Value,
    program: ProgramId,
    function: u32,
    env: Value,
    numeric: bool,
    cross: bool,
}

/// The activation facts of a callee body, derived once when its target is resolved.
#[derive(Clone, Copy)]
pub(super) struct ActivationFacts {
    settles: bool,
    settles_in_environment: bool,
    environment: bool,
    registers_only: bool,
}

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
        let cross = program != self.active.program;
        let code = self.callee_code(code, program, function, cross)?;
        // A function link already proves that the body is reusable across closures.
        if let Some(known) = self.lane_stack.function_target(program, function, cross) {
            let target = self.closure_target(code, program, callee, env, known)?;
            self.remember_target(target, false, cross);
            return Some(target);
        }
        if !self.call_admitted_in_lane(now, program, function) {
            return None;
        }
        let body = code.function_get(function as usize)?;
        let site = CallSite {
            callee,
            program,
            function,
            env,
            numeric: body.numeric_body(),
            cross,
        };
        self.resolve_body_target(code, body, site)
    }

    /// The target of the instance initializer `function` of `program`, run for a derived constructor whose
    /// environment is `env` (`Vm::run_instance_initializer`'s callee). It has no function object, so it is
    /// not remembered: `remember_target` keys entries by callee.
    pub(crate) fn initializer_target(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        function: u32,
        env: Value,
    ) -> Option<ScriptCallTarget> {
        let body = code.function_get(function as usize)?;
        let site = CallSite {
            callee: Value::UNDEFINED,
            program,
            function,
            env,
            numeric: body.numeric_body(),
            cross: false,
        };
        self.resolve_body_target(code, body, site)
    }

    /// Whether a call of `function` of `program` may (or, where `now`, must) derive its view.
    fn call_admitted_in_lane(&self, now: bool, program: ProgramId, function: u32) -> bool {
        if now {
            self.call_derives_in_lane(program, function, true)
        } else {
            self.call_may_derive_in_lane(program, function)
        }
    }

    /// The callee's code: the active program's, or for a `cross` callee its own residual, which
    /// the lane admits (`admits_in_lane`). The root function takes no target.
    fn callee_code<'c>(
        &self,
        code: &'c ResidualProgram,
        program: ProgramId,
        function: u32,
        cross: bool,
    ) -> Option<&'c ResidualProgram> {
        if function == quench_runtime::vm::ROOT_FUNCTION_ID {
            return None;
        }
        if !cross {
            return Some(code);
        }
        // SAFETY: no program is installed or retired while a call resolves, so the residual lives
        // through the lane run.
        let callee_code = unsafe { &*std::ptr::from_ref(self.programs.residual(program)?) };
        self.admits_in_lane(program, callee_code)
            .then_some(callee_code)
    }

    /// Resolve the target of a callee body that the lane may run: a frame target when the body
    /// needs one, else its activation with its view.
    fn resolve_body_target(
        &mut self,
        code: &ResidualProgram,
        body: &quench_runtime::bytecode::Function,
        site: CallSite,
    ) -> Option<ScriptCallTarget> {
        let plan = body.call_plan(code);
        // An arrow binds the `this` of its environment, found once here: one still
        // uninitialized (before `super()`) leaves its calls to the general path, uncached.
        let lexical_this = self.lexical_this_of(body, site.env)?;
        let facts = self.activation_facts(body, &plan, site);
        let Some(view) = self.body_view(body, site, facts) else {
            // The function needs a frame, which the target records so its calls take one
            // without resolving it again.
            return Some(self.frame_target(site));
        };
        let tier_may_claim = self.js_tier_may_claim(code, site.program, site.function);
        // SAFETY: the view is the one the program store keeps for this site's target.
        let shape =
            unsafe { self.target_body_shape(code, body, view, tier_may_claim, facts.environment) };
        // SAFETY: as above.
        unsafe { self.claim_tier_prologue(view, body, &plan, site, shape, facts, tier_may_claim) };
        let target =
            self.body_entry_target(code, body, &plan, site, view, shape, facts, lexical_this)?;
        self.remember_target(target, site.numeric, site.cross);
        Some(target)
    }

    /// The lexical `this` of an arrow body, read from its environment (`Some(None)` for a body that
    /// binds its own); `None` when that `this` is still uninitialized (before `super()`).
    fn lexical_this_of(
        &self,
        body: &quench_runtime::bytecode::Function,
        env: Value,
    ) -> Option<Option<Option<Value>>> {
        if !body.kind.is_arrow() {
            return Some(None);
        }
        let this = self.captured_lexical_this(env);
        if this.is_some_and(Value::is_deleted) {
            return None;
        }
        Some(Some(this))
    }

    /// The activation facts of `body` at `site`: whether its calls settle, and whether its
    /// activation runs in an environment window (`LaneView::environment_window`).
    ///
    /// A numeric body's own frame constructs nothing in place (`LaneContext::script_constructs`),
    /// which its activation would inherit from the caller, so only one that constructs nothing runs
    /// frameless. An environment body runs in an environment activation where every local and closure
    /// record of its view reads one. A settling call is a plain call of the running program, under a
    /// host that observes no promise lifecycle; an async body whose locals and closures ride a window
    /// settles from an environment activation (`settles_in_environment`).
    fn activation_facts(
        &self,
        body: &quench_runtime::bytecode::Function,
        plan: &quench_runtime::bytecode::CallPlan,
        site: CallSite,
    ) -> ActivationFacts {
        let (may_settle, settles_in_environment) =
            self.settling_calls(body, plan, site.cross || site.numeric);
        let environment = self.environment_activation(plan, site, settles_in_environment);
        let settles_in_environment = settles_in_environment && environment;
        // A non-suspending async body of the running program activates for its plain calls,
        // whose promise its return settles (`CallEntry::Settles`); across programs, or under a
        // host that observes promise lifecycles, its calls take a frame.
        let settles = (plan.settles_in_loop || settles_in_environment) && may_settle;
        // A non-suspending async body runs in registers only as a settling activation.
        let registers_only = plan.registers_only && (settles || !plan.settles_in_loop);
        ActivationFacts {
            settles,
            settles_in_environment,
            environment,
            registers_only,
        }
    }

    /// Whether a body of `site` activates in an environment window: its view has one, and it is not
    /// numeric.
    fn environment_activation(
        &self,
        plan: &quench_runtime::bytecode::CallPlan,
        site: CallSite,
        settles_in_environment: bool,
    ) -> bool {
        !plan.registers_only
            && (plan.environment_activation || settles_in_environment)
            && !site.numeric
            && self
                .view_any_in_lane(site.program, site.function)
                .is_some_and(|view| unsafe { &*view }.environment_window.is_some())
    }

    /// The view a callee body activates with, where it takes one. Across programs a construction
    /// leaves its calls a frame.
    fn body_view(
        &self,
        body: &quench_runtime::bytecode::Function,
        site: CallSite,
        facts: ActivationFacts,
    ) -> Option<*const LaneView> {
        if !(facts.registers_only || facts.environment)
            || site.numeric
                && body
                    .code
                    .iter()
                    .any(|packed| quench_runtime::staged::constructs(body.widened(*packed).op()))
        {
            None
        } else {
            self.view_any_in_lane(site.program, site.function)
        }
    }

    /// The frame target of a callee that needs a frame, recorded so its calls take one.
    fn frame_target(&mut self, site: CallSite) -> ScriptCallTarget {
        let target = ScriptCallTarget {
            callee: site.callee,
            admission: self.lane_stack.target_admission(site.program),
            function: site.function,
            env: site.env,
            entry: CallEntry::Frame,
            ..EMPTY_SCRIPT_CALL_TARGET
        };
        self.remember_target(target, site.numeric, site.cross);
        target
    }

    /// The body shape of a view's target, derived once per view (`TargetBody`).
    unsafe fn target_body_shape(
        &self,
        code: &ResidualProgram,
        body: &quench_runtime::bytecode::Function,
        view: *const LaneView,
        tier_may_claim: bool,
        environment: bool,
    ) -> TargetBody {
        // SAFETY: the program store keeps a derived view alive with its program.
        *unsafe { &*view }.target_body.get_or_init(|| {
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
                initializes: constructs
                    && !body.kind.derived()
                    && body.only_initializes_this_fields(&code.constants),
                leaf: (entry == CallEntry::Activates)
                    .then(|| leaf_body(body, code, |atom| self.is_private_name(atom)))
                    .flatten()
                    // The claim is a fact of the body (`js_tier_may_claim`): it holds for the view.
                    .filter(|_| !tier_may_claim && !is_ujit_leaf(body))
                    // SAFETY: the program store keeps a derived view alive with its program.
                    .inspect(|&form| unsafe { &*view }.specialize_leaf_returns(form)),
            }
        })
    }

    /// Claim the view's body for the tier prologue where the tier may run it.
    #[allow(clippy::too_many_arguments)]
    unsafe fn claim_tier_prologue(
        &self,
        view: *const LaneView,
        body: &quench_runtime::bytecode::Function,
        plan: &quench_runtime::bytecode::CallPlan,
        site: CallSite,
        shape: TargetBody,
        facts: ActivationFacts,
        tier_may_claim: bool,
    ) {
        let ujit_leaf = is_ujit_leaf(body);
        if !facts.settles
            && self.claims_across(site.cross)
            && !body.rest
            // A `keeps_arguments` target activates in the keeping form, whose window no body
            // run reads yet: its rows lower (`ArgumentsLength`, `ArgumentGet`), the entry does
            // not (lane-bodies claim for keeping activations).
            && !plan.keeps_arguments
            && shape.entry == CallEntry::Activates
            && (tier_may_claim || ujit_leaf)
            // SAFETY: as below.
            && (!self.programs.js_jit_lane_methods_enabled() || unsafe { &*view }.tier_unclaimed_in_lane())
        {
            // SAFETY: the program store keeps a derived view alive with its program.
            let view_ref = unsafe { &*view };
            view_ref.claim_for_tier(
                tier_prologue_row(),
                site.function,
                body.params,
                !body.kind.is_arrow(),
            );
            if quench_runtime::jit_mode::process().allows(quench_runtime::jit_mode::Depth::Full)
                && body_has_calls(body)
            {
                view_ref.mark_call_demanded();
            }
        } else if shape.leaf.is_some() {
            // A leaf form is the body's final form (its returns are specialized for good): it never warms toward a
            // body, so its callers stop waiting for one and plan the call as the leaf it is (`late_callee_in_loops`).
            // SAFETY: as above.
            unsafe { &*view }.decline_leaf_body();
        }
    }

    /// The target of a callee body that activates with `view`: its calling shape, frame
    /// requirements and capture slots.
    #[allow(clippy::too_many_arguments)]
    fn body_entry_target(
        &mut self,
        code: &ResidualProgram,
        body: &quench_runtime::bytecode::Function,
        plan: &quench_runtime::bytecode::CallPlan,
        site: CallSite,
        view: *const LaneView,
        shape: TargetBody,
        facts: ActivationFacts,
        lexical_this: Option<Option<Value>>,
    ) -> Option<ScriptCallTarget> {
        let entry = target_entry(
            body,
            plan,
            &shape,
            (facts.settles, facts.environment, site.cross),
        );
        Some(ScriptCallTarget {
            callee: site.callee,
            admission: self.lane_stack.target_admission(site.program),
            function: site.function,
            env: site.env,
            view,
            registers: body.registers,
            room: window_room(body, facts.environment)?,
            params: body.params,
            this_binding: this_binding(lexical_this, body.strict),
            lexical_this: self.lexical_value(lexical_this, body.strict),
            forms: call_forms(code, body, plan, site, shape, facts, lexical_this),
            fill: u8::try_from(code.entry_fill(body)).unwrap_or(u8::MAX),
            // A read target answers its call through the callee's own field sites, which
            // only its program's caches index.
            entry,
            capture: self.target_capture(code, site.program, site.env),
            forwarded_method: self.forwarded_method(code, body, plan, shape),
        })
    }

    /// The `this` value a target's calls bind: the lexical one of an arrow, else undefined when
    /// strict, else the realm's global object.
    fn lexical_value(&self, lexical_this: Option<Option<Value>>, strict: bool) -> Value {
        match lexical_this {
            Some(this) => this.unwrap_or(Value::UNDEFINED),
            None if strict => Value::UNDEFINED,
            None => self.realm.globals,
        }
    }

    /// The index of a body's forwarded `this` method, or `NO_FORWARDED_METHOD`.
    fn forwarded_method(
        &mut self,
        code: &ResidualProgram,
        body: &quench_runtime::bytecode::Function,
        plan: &quench_runtime::bytecode::CallPlan,
        shape: TargetBody,
    ) -> u16 {
        match (plan.forwards_arguments && shape.constructs)
            .then(|| body.forwarded_this_method(&code.constants))
            .flatten()
        {
            Some(method) => self.lane_stack.forwarded_method_index(method),
            None => NO_FORWARDED_METHOD,
        }
    }

    /// Whether a callee of another program (where `cross`) may take the tier prologue: a lane
    /// body runs in its own program's context, which the activation enters first.
    fn claims_across(&self, cross: bool) -> bool {
        !cross || self.programs.js_jit_lane_methods_enabled()
    }

    /// Record a resolved `target`, also as its function's unless its closure is numeric; a
    /// `cross` one among the other programs' targets.
    pub(crate) fn remember_target(&mut self, target: ScriptCallTarget, numeric: bool, cross: bool) {
        let most = script_call_targets(self.heap_reads().memory_policy());
        let calls = &mut self.lane_stack.resolved;
        let targets = if cross {
            &mut calls.cross_targets
        } else {
            &mut calls.script_targets
        };
        targets.remember(target, numeric, most);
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
        // A frameless activation's function has no environment of its own: its depth-0 captures
        // are the closure environment's dense slots (`Vm::environment_capture_slots`).
        let Some(quench_runtime::tier_surface::EnvironmentRecord {
            function,
            slots,
            scope,
            ..
        }) = self.heap_reads().environment(env)
        else {
            return std::ptr::null();
        };
        let scope = self.heap_reads().scope_view(*scope);
        // A root environment's slot may project a global var, a global lexical binding or an
        // import, which reads go through; a strict eval's bindings are read as any other.
        if *function == u32::MAX
            || (*function == quench_runtime::vm::ROOT_FUNCTION_ID
                && (scope.program() != Some(program.raw())
                    || !self.programs.root_slots_are_bindings(program)))
        {
            return std::ptr::null();
        }
        let Some(capture) = self.heap_reads().dense_environment_storage(*slots) else {
            return std::ptr::null();
        };
        if environment_admits_every_direct_store(code, &self.programs, program, *function, scope) {
            self.write_barrier(env);
            return capture.map_addr(|address| address | CAPTURE_STORES);
        }
        capture
    }
}

fn is_ujit_leaf(body: &quench_runtime::bytecode::Function) -> bool {
    const MIN_UJIT_LEAF_INSNS: usize = 12;
    body.code.len() >= MIN_UJIT_LEAF_INSNS
        && quench_runtime::jit_mode::process().allows(quench_runtime::jit_mode::Depth::Full)
}

fn body_has_calls(body: &quench_runtime::bytecode::Function) -> bool {
    body.instructions().any(|i| {
        matches!(
            quench_runtime::staged::Operation::<u64, ()>::of(i),
            Some(quench_runtime::staged::Operation::Call(_))
        )
    })
}
