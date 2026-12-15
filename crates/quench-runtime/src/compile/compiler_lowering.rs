use super::body_lexical::lexical_names;
use super::*;
use crate::bitset::BitSet;

impl<'a> Compiler<'a> {
    pub(super) fn collect_body_lexical_bindings(
        &mut self,
        body: &[Statement<'_>],
    ) -> Vec<(Atom, LexicalBindingKind)> {
        let mut bindings = Vec::new();
        for statement in body {
            let Some((names, kind)) = lexical_names(statement) else {
                continue;
            };
            for name in names {
                let atom = self.atom(&name);
                if !bindings.iter().any(|(candidate, _)| *candidate == atom) {
                    bindings.push((atom, kind));
                }
            }
        }
        bindings
    }
    /// The local slots a function body keeps in registers, and the promoted slots a nested
    /// function may write (clobbered). `eligible` states the activation's own conditions;
    /// the body's fixed-register facts and the register budget decide the rest. Ordinary
    /// functions and arrows share this plan. `own_arguments` is a function's strictness and
    /// parameters, whose own `arguments` binding a body may read; an arrow has none, so any
    /// `arguments` it names keeps its locals in frame slots.
    #[allow(clippy::too_many_arguments)]
    /// Whether a sloppy `arguments` object over `own_arguments` never aliases the parameters in
    /// a way the body can see: a strict one is a copy, and so is one the body cannot observe.
    pub(super) fn arguments_unaliased(
        &self,
        eligible: bool,
        own_arguments: Option<(bool, &[Atom])>,
        register_local_facts: &early::FixedRegisterLocalFacts<'_>,
    ) -> bool {
        let rebinds_parameter = |parameters: &[Atom]| {
            parameters.iter().any(|atom| {
                register_local_facts
                    .bound_names
                    .contains(&self.atoms[atom.index()])
            })
        };
        // A strict `arguments` object is a copy of the values passed, which no parameter
        // write reaches; a sloppy one aliases the parameters (`Function::arguments_alias_parameters`)
        // unless the body rebinds no parameter and cannot observe the mapping
        // (`FixedRegisterLocalFacts::arguments_mapping_unobserved`).
        eligible
            && own_arguments.is_some_and(|(strict, parameters)| {
                !strict
                    && !rebinds_parameter(parameters)
                    && register_local_facts.arguments_mapping_unobserved(
                        parameters.iter().map(|atom| &self.atoms[atom.index()]),
                    )
            })
    }

    /// Whether the body's `arguments` use lets its locals promote: a body that never reads
    /// `arguments` always lets them, and one that does only with a strict or unaliased object.
    pub(super) fn arguments_allow_promotion(
        arguments: early::ArgumentsUse,
        own_arguments: Option<(bool, &[Atom])>,
        unaliased_arguments: bool,
    ) -> bool {
        match (arguments, own_arguments) {
            (early::ArgumentsUse::None, _) => true,
            (_, None) => false,
            (_, Some((strict, _))) => strict || unaliased_arguments,
        }
    }

    /// The promoted locals whose names a nested function writes, which such a function may clobber.
    pub(super) fn clobbered_local_slots(
        &self,
        promoted_local_slots: &[u16],
        locals: &[Atom],
        register_local_facts: &early::FixedRegisterLocalFacts<'_>,
    ) -> Vec<u16> {
        promoted_local_slots
            .iter()
            .copied()
            .filter(|&slot| {
                register_local_facts
                    .nested_written_names
                    .contains(&self.atoms[locals[usize::from(slot)].index()])
            })
            .collect()
    }

    pub(super) fn promoted_local_plan(
        &mut self,
        eligible: bool,
        async_body: bool,
        arguments_only: Option<usize>,
        own_arguments: Option<(bool, &[Atom])>,
        body: &[Statement<'_>],
        expression_body: Option<&Expression<'_>>,
        locals: &[Atom],
        function_scope: &BitSet,
        lexical_atoms: &[Atom],
        self_binding_slot: Option<u16>,
    ) -> PromotedLocalPlan {
        let (register_local_facts, parameters_only, unaliased_arguments) = match self
            .promotion_facts(eligible, async_body, own_arguments, body, expression_body)
        {
            Ok(facts) => facts,
            Err(plan) => return plan,
        };
        let promoted_local_slots = self.promotable_slots(
            locals,
            arguments_only,
            parameters_only,
            own_arguments,
            function_scope,
            lexical_atoms,
            self_binding_slot,
        );
        let clobbered_local_slots =
            self.clobbered_local_slots(&promoted_local_slots, locals, &register_local_facts);
        PromotedLocalPlan {
            promoted_local_slots,
            clobbered_local_slots,
            unaliased_arguments,
        }
    }

    /// The facts a body's promotion reads: its register-local facts, whether only its parameters
    /// may be promoted and whether its arguments are unaliased. A body that may not promote any
    /// local gives its plan in the error.
    fn promotion_facts<'s>(
        &self,
        eligible: bool,
        async_body: bool,
        own_arguments: Option<(bool, &[Atom])>,
        body: &[Statement<'s>],
        expression_body: Option<&Expression<'s>>,
    ) -> Result<(early::FixedRegisterLocalFacts<'s>, bool, bool), PromotedLocalPlan> {
        let register_local_facts = early::fixed_register_local_facts(body, expression_body);
        let unaliased_arguments =
            self.arguments_unaliased(eligible, own_arguments, &register_local_facts);
        let parameters_only = parameters_only_promotion(
            &self.atoms,
            async_body,
            &register_local_facts,
            own_arguments,
        );
        if promotion_allowed(
            eligible,
            &register_local_facts,
            parameters_only,
            own_arguments,
            unaliased_arguments,
        ) {
            Ok((register_local_facts, parameters_only, unaliased_arguments))
        } else {
            Err(PromotedLocalPlan {
                unaliased_arguments,
                ..Default::default()
            })
        }
    }

    /// The local slots promoted to registers, in slot order; past the register budget none are.
    fn promotable_slots(
        &mut self,
        locals: &[Atom],
        arguments_only: Option<usize>,
        parameters_only: bool,
        own_arguments: Option<(bool, &[Atom])>,
        function_scope: &BitSet,
        lexical_atoms: &[Atom],
        self_binding_slot: Option<u16>,
    ) -> Vec<u16> {
        let arguments_atom = self.atom("arguments");
        let mut promoted_local_slots = promotable_local_slots(
            &self.atoms,
            locals,
            arguments_only,
            parameters_only,
            own_arguments,
            arguments_atom,
            function_scope,
            lexical_atoms,
            self_binding_slot,
        );
        // Promoted locals take the lowest registers; past half the register domain a
        // function keeps its locals in frame slots so its temporaries still fit.
        if promoted_local_slots.len() > usize::from(PROMOTED_LOCAL_REGISTER_BUDGET) {
            promoted_local_slots.clear();
        }
        promoted_local_slots.sort_unstable();
        promoted_local_slots
    }

    /// The binding of a named expression's own name, unless a function-scope binding shadows it.
    pub(super) fn self_name_binding(
        &mut self,
        name_binding: Option<Atom>,
        function_scope: &BitSet,
        locals: &mut Vec<Atom>,
        id: u32,
    ) -> Option<(Atom, Atom)> {
        name_binding.and_then(|source_name| {
            if function_scope.contains(source_name.index()) {
                None
            } else {
                let name = self.atoms[source_name.index()].to_string();
                let binding = self.atom(&format!(
                    "{name}{}{id}",
                    crate::bytecode::SELF_BINDING_MARKER
                ));
                locals.push(binding);
                Some((source_name, binding))
            }
        })
    }

    pub(super) fn compile_function(
        &mut self,
        name: Option<&str>,
        params: &[String],
        body: FunctionBody<'_>,
        scopes: &capture_scope::ScopeChain,
        parent: Option<u32>,
        options: FunctionOptions<'_>,
    ) -> u32 {
        let (body, expression_body) = match body {
            FunctionBody::Statements(body) => (body, None),
            FunctionBody::Expression(expression) => (&[][..], Some(expression)),
        };
        let streamed = self
            .lazy
            .body_stream
            .take()
            .or_else(|| self.later_run(parent, options.source_span));
        if let Some(id) = self.skip_replayed_child() {
            return id;
        }
        let source = FunctionSource {
            name,
            body,
            expression_body,
            parent,
            id: self.functions.reserve(),
            options: &options,
        };
        let (layout, plan) = self.plan_function(&source, params, streamed.is_some());
        let binds_dynamically = plan.parameters.direct_eval.binds_dynamically();
        let mut function = function_assembly::open_function(self, &source, layout, &plan, scopes);
        let parameter_end_pc = function_assembly::emit_prologue(&mut function, &source, &plan);
        function_assembly::emit_function_body(&mut function, &source, &plan, streamed);
        let result = function_assembly::function_record(function, &source, plan, parameter_end_pc);
        self.functions.set(source.id, result);
        self.names.dynamic_binding_scopes -= u32::from(binds_dynamically);
        self.record_function_exit(source.id);
        source.id
    }

    /// Makes the anonymous function definition `id` with `name`, when it has none of its own
    /// and is no class constructor; whether it did. A replay skips the definition, which the
    /// load named exactly when it could.
    pub(super) fn name_made_function(&mut self, id: u32, name: Atom) -> bool {
        if let Some(function) = self.functions.get_mut(id) {
            let nameable = unnamed_definition(
                function.name,
                function.inferred_name,
                function.kind.is_class_constructor(),
            );
            if nameable {
                function.inferred_name = Some(name);
            }
            return nameable;
        }
        let Some(header) = self.functions.header_without_record(id) else {
            return false;
        };
        if self.replays.replay_target.is_some() {
            // A replay skipped the definition, which the load named exactly when it could.
            return replayed_name_fits(&header, name);
        }
        // The load finished and released the definition before naming it.
        let nameable = unnamed_definition(
            header.name,
            header.inferred_name,
            header.kind.is_class_constructor(),
        );
        if nameable {
            self.functions.name_released(id, name);
            if let Some(encoding) = &mut self.replays.load_encoding {
                encoding.name(id, name.raw());
            }
        }
        nameable
    }

    /// Whether code nested in function `owner` can reach its `arguments` binding in local
    /// `slot`. Only an arrow shares its enclosing function's `arguments`; every other function
    /// binds its own. So the binding is reachable exactly where a function nested in `owner`
    /// through arrows alone captures the slot, or resolves names at run time (direct eval, a
    /// `with` statement or an enclosing one), which may denote it.
    pub(super) fn arrows_reach_arguments(&self, owner: u32, slot: u16) -> bool {
        let facts = &self.replays.function_facts;
        // Ids are reserved in pre-order, so only later ids nest in `owner`; uncompiled ones name no arrow.
        facts.after(owner + 1).iter().any(|function| {
            // The function levels between `function` and `owner`, along arrows alone.
            let mut distance = 0;
            let mut current = function;
            loop {
                if !current.is_arrow {
                    return false;
                }
                distance += 1;
                match current.parent {
                    Some(parent) if parent == owner => break,
                    Some(parent) => match facts.get(parent) {
                        Some(parent) => current = parent,
                        None => return false,
                    },
                    None => return false,
                }
            }
            function.dynamic_access
                || function.contains_with
                || function
                    .captures
                    .iter()
                    .any(|&(at, captured)| at as usize == distance && captured == slot)
        })
    }

    pub(super) fn formal_length(params: &oxc_ast::ast::FormalParameters<'_>) -> usize {
        params
            .items
            .iter()
            .take_while(|item| item.initializer.is_none())
            .count()
    }

    /// The argument registers of each method site: at load the compiler's own sites; in a
    /// replay, which adds none, the finished program's.
    pub(super) fn method_arguments(&self) -> &dyn liveness::MethodArguments {
        match self.replays.replay_program {
            Some(program) => program,
            None => &self.sites.method_sites,
        }
    }

    /// The specializing rewrites of one function, the only finishing pass that adds sites.
    pub(super) fn rewrite_function(&mut self, function: &mut BcFunction) {
        if self.mode == SpecializationMode::Enabled {
            let methods: &dyn liveness::MethodArguments = match self.replays.replay_program {
                Some(program) => program,
                None => &self.sites.method_sites,
            };
            rewrite::apply(&mut rewrite::RewriteCx {
                function,
                methods,
                field_sites: &mut self.sites.field_sites,
                superinstructions: self.sites.superinstructions.as_slice(),
                current: None,
                scratch: &mut self.scratch,
            });
        }
    }

    /// The finishing passes of one function after every function's rewrites: its dispatch
    /// class (`settle_dispatch`), then the passes the class leaves (`lower_settled`).
    pub(super) fn lower_function(
        &mut self,
        function: &mut BcFunction,
        undefined_constant: u32,
    ) -> Option<Vec<liveness::RegisterSet>> {
        self.settle_dispatch(function);
        // Field borrows, not `method_arguments()`, so the scratch borrows alongside the tables.
        let methods: &dyn liveness::MethodArguments = match self.replays.replay_program {
            Some(program) => program,
            None => &self.sites.method_sites,
        };
        lower_settled(
            function,
            &LoweringTables {
                object_sites: self.sites.object_sites.as_slice(),
                methods,
                field_sites: self.sites.field_sites.as_slice(),
                superinstructions: self.sites.superinstructions.as_slice(),
                specialized: self.mode == SpecializationMode::Enabled,
                undefined_constant,
            },
            |atom| self.atoms.get(atom),
            &mut self.scratch,
        )
    }

    /// The lowering passes the dispatch class reads (shared returns and strict sets), then
    /// the class itself (`FunctionHeader::dispatch`).
    pub(super) fn settle_dispatch(&self, function: &mut BcFunction) {
        rewrite::return_through_shared_returns(function);
        rewrite::express_strict_sets(function);
        function.dispatch = if self.mode == SpecializationMode::Enabled {
            Self::dispatch_class(&function.code, &function.wide)
        } else {
            DispatchClass::General
        };
    }

    /// `settle_dispatch` for a function whose lowering ends there, which therefore drops the
    /// `Nop`s its rewrites left (`lower_settled` does so for the functions it lowers).
    pub(super) fn settle_dispatch_only(&mut self, function: &mut BcFunction) {
        self.settle_dispatch(function);
        rewrite::remove_nops(function, &mut None, &mut self.scratch);
    }

    pub(super) fn dispatch_class(code: &[Instr], wide: &[WideInstruction]) -> DispatchClass {
        if !wide.is_empty() {
            return DispatchClass::General;
        }
        let live = rewrite::live_count(code);
        let binaries = code
            .iter()
            .filter(|instruction| instruction.op().traits().has(Traits::BINARY_RESULT))
            .count();
        if live >= NUMERIC_DISPATCH_MIN_LIVE
            && binaries * NUMERIC_DISPATCH_SHARE_DENOMINATOR >= live
        {
            DispatchClass::Numeric
        } else {
            DispatchClass::General
        }
    }

    /// Renames the operations of `function`'s plain local slots, which it returns.
    pub(super) fn specialize_plain_local_operations(
        function: &mut BcFunction,
        superinstructions: &[crate::bytecode::Superinstruction],
        flow: &crate::bytecode::initialization::FlowCell,
    ) -> crate::bitset::BitSet {
        let plain_slots = function.plain_local_slots_in(superinstructions, flow);
        for instruction in &mut function.code {
            if let Some(plain) = plain_local_form(instruction.op())
                && plain_slots.contains(instruction.local_slot())
            {
                instruction.set_op(plain);
            }
        }
        for instruction in &mut function.wide {
            if let Some(plain) = plain_local_form(instruction.op())
                && plain_slots.contains(instruction.local_slot())
            {
                instruction.set_op(plain);
            }
        }
        plain_slots
    }
}

/// Whether a definition has no name yet, so the load may infer one for it.
/// The fewest live instructions a function needs before a numeric dispatch class pays off.
const NUMERIC_DISPATCH_MIN_LIVE: usize = 32;
/// Binary-result instructions must be at least one `NUMERIC_DISPATCH_SHARE_DENOMINATOR`th of the live ones.
const NUMERIC_DISPATCH_SHARE_DENOMINATOR: usize = 3;

fn unnamed_definition(
    name: Option<Atom>,
    inferred_name: Option<Atom>,
    class_constructor: bool,
) -> bool {
    name.is_none() && inferred_name.is_none() && !class_constructor
}

/// Whether a replayed definition, which the load named when it could, takes `name` as its name.
fn replayed_name_fits(header: &crate::bytecode::FunctionHeader, name: Atom) -> bool {
    header.name.is_none()
        && !header.kind.is_class_constructor()
        && header.inferred_name == Some(name)
}

/// Whether a body's locals may be promoted to registers at all.
fn promotion_allowed(
    eligible: bool,
    facts: &early::FixedRegisterLocalFacts<'_>,
    parameters_only: bool,
    own_arguments: Option<(bool, &[Atom])>,
    unaliased_arguments: bool,
) -> bool {
    eligible
        && (facts.safe || parameters_only)
        && Compiler::arguments_allow_promotion(facts.arguments, own_arguments, unaliased_arguments)
}
