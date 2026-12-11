//! The call plan and the derived facts a function packs for its calls.

#[allow(unused_imports)]
use super::*;

impl Function {
    /// The function's `CallPlan`, derived on first use.
    #[inline(always)]
    pub fn call_plan(&self, tables: &impl FactTables) -> CallPlan {
        CallPlan::from_bits(u32::from(*self.call_plan.get_or_init(|| {
            u16::try_from(self.derive_call_plan(tables).to_bits())
                .expect("the plan's flags fit 16 bits")
        })))
    }

    /// Whether an async body settles its call's promise from its activation: one that never
    /// suspends runs to completion there, and one whose suspension keeps only its registers
    /// (`suspended_registers`) leaves its caller the promise at its first `await`, its
    /// registers becoming the continuation the reaction resumes.
    #[inline]
    pub(super) fn settles_in_loop(&self, suspended_registers: bool) -> bool {
        self.is_async
            && !self.is_generator
            && !self.is_class_constructor
            && !self.derived_constructor
            && (!self.suspends() || suspended_registers)
    }

    pub(super) fn derive_call_plan(&self, tables: &impl FactTables) -> CallPlan {
        let shape = self.activation_shape(tables);
        let suspension = self.suspension_shape(tables, &shape);
        CallPlan {
            environment_activation: suspension.environment_activation,
            suspended_registers: suspension.suspended_registers,
            suspended_environment: suspension.suspended_environment,
            admits_direct_eval: self.evals_in_scope()
                && (suspension.environment_activation || suspension.suspended_environment),
            plain: shape.layout.ordinary && self.arguments_slot.is_none(),
            in_loop: shape.in_loop,
            settles_in_loop: suspension.settles_in_loop,
            legacy_reflection: shape.legacy_reflection,
            live_parameters: shape.live_parameters,
            addresses_locals: shape.addresses_locals,
            forwards_arguments: shape.forwards_arguments,
            keeps_arguments: shape.kept_arguments.is_some(),
            reads_passed_arguments: self.reads_passed_arguments_only(),
            registers_only: self.registers_only_plan(&shape, suspension.settles_in_loop),
        }
    }

    /// The register layout and call facts of this body's activation, derived from its static shape.
    pub(super) fn activation_shape(&self, tables: &impl FactTables) -> ActivationShape {
        let layout = self.register_layout(tables);
        let in_loop = !self.is_async
            && !self.is_generator
            && !self.is_class_constructor
            && !self.derived_constructor;
        let kept_arguments = self.kept_arguments();
        let addresses_locals = self.instructions().any(|instruction| {
            instruction.op().captures_environment()
                || instruction.addressed_local_slots().next().is_some()
        });
        let reaches_only_forwarded_arguments = kept_arguments.is_some()
            && self.instructions().all(|instruction| {
                instruction
                    .addressed_local_slots()
                    .all(|slot| Some(slot) == self.arguments_slot)
            });
        ActivationShape {
            layout,
            in_loop,
            legacy_reflection: !self.has_restricted_legacy_caller_access(),
            live_parameters: self.reflects_live_parameters(tables),
            kept_arguments,
            forwards_arguments: kept_arguments == Some(KeptArguments::Forwards),
            addresses_locals,
            reaches_only_forwarded_arguments,
        }
    }

    /// The register layout a body takes: laid out as its registers whatever kind of function
    /// it is (`settles_registers_only` included), and the narrower layouts of its ordinary,
    /// frameless and settling forms.
    pub(super) fn register_layout(&self, tables: &impl FactTables) -> RegisterLayout {
        let any_kind = self.registers_layout_of_any_kind();
        let registers_layout = any_kind && !self.is_generator && !self.is_async;
        // Plain but for an `arguments` binding. An arrow's `this` is its environment's, which
        // its activation binds (`Vm::lexical_activation_this`). One that reaches `super` reads a
        // hidden name (`activation_binding_reads`) or its home as a capture, as any closure does.
        // Ordinary but for a rest parameter, which a frameless activation gathers
        // (`CallEntry::Gathers`) and a plain frame does not.
        let ordinary_with_rest = registers_layout && !self.activation_binding_reads(tables);
        // A base class constructor laid out as an ordinary function runs frameless when
        // constructed (`script_construct_miss`); its calls, which throw, keep a frame.
        let constructs_frameless = registers_layout && self.constructs_frameless(tables);
        // A non-suspending async body laid out as an ordinary one's, which keeps no passed
        // values: its activation settles its call's promise.
        RegisterLayout {
            any_kind,
            ordinary_with_rest,
            constructs_frameless,
            ordinary: ordinary_with_rest && !self.rest,
            settles_with_registers: any_kind
                && !self.body_binding_reads(tables)
                && !self.rest
                && self.arguments_slot.is_none(),
        }
    }

    /// Whether a base class constructor laid out as an ordinary function is one that runs
    /// frameless when constructed: it has no rest parameter and reads no binding beside its class.
    #[inline]
    pub(super) fn constructs_frameless(&self, tables: &impl FactTables) -> bool {
        self.is_class_constructor && !self.rest && !self.binding_reads_beside_class(tables)
    }

    /// Whether the body is laid out as its registers whatever kind of function it is: a
    /// closure-free activation of a function that keeps every parameter in its own register.
    pub(super) fn registers_layout_of_any_kind(&self) -> bool {
        let promoted_parameters = self
            .local_registers
            .iter()
            .filter(|entry| entry.local < self.params)
            .count();
        // A plain activation makes no closure, whichever bindings it would see.
        self.parent.is_some()
            && !self.derived_constructor
            && self.self_binding_slot.is_none()
            && !self.inherited_with_scope
            && promoted_parameters == usize::from(self.params)
            && self
                .instructions_of(|op| op == Op::MakeClosure)
                .next()
                .is_none()
    }

    /// Whether each of the activation's suspension facts holds: the environment it rides, the
    /// registers it keeps when suspended, and the async settling of its loop.
    pub(super) fn suspension_shape(
        &self,
        tables: &impl FactTables,
        shape: &ActivationShape,
    ) -> Suspension {
        let environment_activation = self.environment_activation(tables, shape);
        let suspendable = self.suspends_in_record();
        let suspended_registers = suspendable
            && shape.layout.any_kind
            && !self.rest
            && self.arguments_slot.is_none()
            && !shape.addresses_locals
            && !self.has_dynamic_scope_access();
        Suspension {
            environment_activation,
            suspended_registers,
            suspended_environment: self
                .suspended_environment(tables, suspendable && !suspended_registers),
            settles_in_loop: self.settles_in_loop(suspended_registers),
        }
    }

    /// Whether an ordinary call's activation, or a base class constructor's construction
    /// (`constructs_frameless`), rides an environment window. An ordinary call places
    /// its arguments in the window's locals and fills the registers with `undefined`, but for the
    /// parameters promoted in place, parameter `k` in register `k` (`parameters_promoted_in_place`),
    /// which it places in their registers as a plain activation's call does: a function that makes
    /// closures keeps the parameters none of them names there (one-frame-one-call.md F6). Any
    /// other promoted local has no window home.
    pub(super) fn environment_activation(
        &self,
        tables: &impl FactTables,
        shape: &ActivationShape,
    ) -> bool {
        (shape.in_loop || self.constructs_frameless(tables))
            && self.parent.is_some()
            && (self.local_registers.is_empty() || self.parameters_promoted_in_place() != 0)
            && self.initial_register == InitialRegister::Undefined
            && self.locals_ride_window(tables)
    }

    /// Whether a suspended frame's locals and closures ride an environment window. Its locals and
    /// closures ride one as an ordinary body's do, and so does the `arguments` object it made on
    /// entry (`arguments_ride_window`); so do its `with` objects and dynamic bindings, which its
    /// record and activation carry. An async module's body is a program's root, which no function
    /// encloses: its slots that stand for imports and global bindings are read through the
    /// activation (`Vm::root_binding`).
    #[inline]
    pub(super) fn suspended_environment(&self, tables: &impl FactTables, suspended: bool) -> bool {
        suspended && (self.parent.is_some() || self.is_async) && self.locals_ride_window(tables)
    }

    /// Whether the body's registers hold its whole activation (`CallPlan::registers_only`).
    pub(super) fn registers_only_plan(
        &self,
        shape: &ActivationShape,
        settles_in_loop: bool,
    ) -> bool {
        let layout = shape.layout;
        let entered = layout.ordinary_with_rest && shape.in_loop
            || layout.constructs_frameless
            || settles_in_loop && layout.settles_with_registers;
        entered
            && self.initial_register == InitialRegister::Undefined
            && self.registers_hold_arguments(shape)
    }

    /// Whether the registers answer the body's `arguments` reads: with no `arguments` binding, an
    /// activation with no captured locals and no legacy reflection of its parameters; with one, a
    /// body that reads only the forwarded values.
    pub(super) fn registers_hold_arguments(&self, shape: &ActivationShape) -> bool {
        if self.arguments_slot.is_none() {
            // A rest body's activation keeps every value passed
            // (`CallEntry::Gathers`), which legacy reflection reads.
            !shape.addresses_locals
                && (!shape.legacy_reflection || shape.live_parameters || self.rest)
        } else {
            shape.reaches_only_forwarded_arguments
        }
    }

    /// The facts below and the call plan, each derived now and packed as an encoding keeps
    /// them (`binary::write_function`): derived lazily, they had cost 3-7% of the instructions
    /// of cached npm runs (axios, playwright), which each run derived again.
    /// `names_resolve_statically` is given: the one fact that reads the enclosing functions,
    /// which a compiler finishing this function early has not finished yet
    /// (`binary::LoadEncoding`).
    pub(crate) fn derived_facts(
        &self,
        tables: &impl FactTables,
        names_resolve_statically: bool,
    ) -> u32 {
        let facts = [
            (
                DerivedFact::ActivationBindings,
                self.activation_bindings_observable(tables),
            ),
            (
                DerivedFact::LiveParameters,
                self.reflects_live_parameters(tables),
            ),
            (DerivedFact::StaticNameScope, names_resolve_statically),
            (
                DerivedFact::DynamicScopeAccess,
                self.has_dynamic_scope_access(),
            ),
        ];
        let flags = facts.iter().fold(
            0,
            |bits, &(fact, holds)| if holds { bits | fact.bit() } else { bits },
        );
        flags | (self.call_plan(tables).to_bits() << DERIVED_FACT_COUNT)
    }

    /// Seeds the facts `derived_facts` packed; a fact already derived keeps its value.
    pub(crate) fn seed_derived_facts(&self, bits: u32) {
        let fact = |fact: DerivedFact| bits & fact.bit() != 0;
        self.seed_lazy_flag(
            LazyFlag::ActivationBindings,
            fact(DerivedFact::ActivationBindings),
        );
        self.seed_lazy_flag(LazyFlag::LiveParameters, fact(DerivedFact::LiveParameters));
        self.seed_lazy_flag(
            LazyFlag::StaticNameScope,
            fact(DerivedFact::StaticNameScope),
        );
        self.seed_lazy_flag(
            LazyFlag::DynamicScopeAccess,
            fact(DerivedFact::DynamicScopeAccess),
        );
        let _ = self
            .call_plan
            .set(u16::try_from(bits >> DERIVED_FACT_COUNT).expect("the plan's flags fit 16 bits"));
    }

    /// Whether each fact `derived_facts` packs is this function's own derivation, whether it
    /// was derived or seeded (`ResidualProgram::validate`). // AUDIT(TOD-2540 #19) open work order (do it, then delete this comment; never delete it unfixed): Stop re-deriving each seeded fact here; trust the proven seeded bits and check nothing a lazy flag already holds.
    pub(crate) fn derived_facts_hold(&self, program: &ResidualProgram) -> bool {
        self.activation_bindings_observable(program)
            == self.derive_activation_bindings_observable(program)
            && self.reflects_live_parameters(program)
                == self.derive_reflects_live_parameters(program)
            && self.names_resolve_statically(program)
                == self.derive_names_resolve_statically(program)
            && self.has_dynamic_scope_access() == self.derive_dynamic_scope_access()
            && self.call_plan(program).to_bits() == self.derive_call_plan(program).to_bits()
    }

    /// Whether the body's whole effect is storing parameters into fields of `this`, each as
    /// passed or a Number in its place where it is falsy, then returning `undefined`
    /// (`initializer_stores`). `constants` is the owning program's table.
    #[inline]
    pub fn only_initializes_this_fields(&self, constants: &[Constant]) -> bool {
        self.initializer_stores(constants).is_some()
    }

    /// The function's `initializer_stores`, derived on first use.
    #[inline(always)]
    pub fn initializer_stores(&self, constants: &[Constant]) -> Option<&[InitializerStore]> {
        self.caches()
            .initializer
            .get_or_init(|| self.derive_initializer_stores(constants).map(Into::into))
            .as_deref()
    }
}
