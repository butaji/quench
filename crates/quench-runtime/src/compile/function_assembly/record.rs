//! Assembling a compiled function's record (`bytecode::Function`) from its code and its plan.
use super::*;

/// The function's `arguments` slot when its code reads it: through a closure that reaches it, a
/// direct eval or a frame-slot read.
fn read_arguments_slot(
    function: &FunctionCompiler<'_, '_>,
    id: u32,
    arguments_slot: Option<u16>,
) -> Option<u16> {
    let captures_locals = function
        .code
        .iter()
        .any(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE))
        || function
            .wide
            .iter()
            .any(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE));
    let reads_binding = |op: Op| op.traits().has(Traits::FRAME_SLOT_READ);
    arguments_slot.filter(|slot| {
        (captures_locals && function.owner.arrows_reach_arguments(id, *slot))
            || function.modes.dynamic_eval
            || function.code.iter().any(|instruction| {
                reads_binding(instruction.op()) && instruction.local_slot() == usize::from(*slot)
            })
            || function.wide.iter().any(|instruction| {
                reads_binding(instruction.op()) && instruction.local_slot() == usize::from(*slot)
            })
    })
}

/// The record's tables settled from its finished code, before anything else of it is read: its
/// static name bindings, its shared `undefined` register and its environment clones.
fn settled_code_record(function: &mut FunctionCompiler<'_, '_>) -> BcFunction {
    // Grown by doubling, these would keep their slack beside the syntax tree until the
    // whole program has compiled.
    trim_slack(&mut function.code);
    BcFunction {
        name_bindings: function.name_bindings(),
        undefined_register: function.used_undefined_register(),
        environment_clones: function.per_site_environment_clones(),
        ..Default::default()
    }
}

/// The record's identity and kind over `settled`: where it sits, its name, its self binding, its
/// strictness and how it is called.
fn function_identity_record(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    plan: &FunctionPlan,
    settled: BcFunction,
) -> BcFunction {
    let options = source.options;
    BcFunction {
        parent: source.parent,
        name: source.name.map(|value| function.owner.atom(value)),
        self_binding_slot: plan.names.self_binding_slot,
        source_span: options.source_span,
        is_async: options.async_function,
        is_generator: options.generator,
        is_class_constructor: options.class_constructor,
        derived_constructor: options.derived_constructor,
        // Only a base class constructor's receiver is made by its own [[Construct]].
        constant_fields: if options.class_constructor && !options.derived_constructor {
            std::mem::take(&mut function.bookkeeping.constant_fields).into()
        } else {
            Default::default()
        },
        super_home_atom: options.super_home_atom,
        constructible: !options.non_constructible && !options.async_function && !options.generator,
        prototype_unobservable: options.prototype_unobservable,
        class_initializer: options.class_initializer,
        strict: plan.body.strict,
        inherited_with_scope: options.with_depth != 0,
        ..settled
    }
}

/// The atoms of the names the formals bind, in order (`Function::parameter_atoms`).
fn bound_parameter_atoms(
    function: &mut FunctionCompiler<'_, '_>,
    defaults: Option<&FormalParameters<'_>>,
) -> Vec<Atom> {
    defaults.map_or_else(Vec::new, |formal| {
        FunctionCompiler::parameter_bound_names(formal)
            .iter()
            .map(|name| function.owner.atom(name))
            .collect()
    })
}

/// The record's parameters over `identity`: their count, the function's `length`, where they end,
/// their bound names and declared types, and whether a rest list of its own collects the rest.
fn parameter_record(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    (params, rest_alias): (usize, bool),
    parameters: ParameterPlan,
    parameter_end_pc: u32,
    identity: BcFunction,
) -> BcFunction {
    let options = source.options;
    let parameter_atoms = bound_parameter_atoms(function, options.defaults);
    BcFunction {
        params: params as u16,
        length: options.defaults.map_or_else(
            || params.saturating_sub(usize::from(options.rest_override)),
            Compiler::formal_length,
        ) as u16,
        parameter_end_pc: if options.generator {
            parameter_end_pc
        } else {
            0
        },
        parameter_atoms: parameter_atoms.into(),
        rare: crate::bytecode::FunctionRare {
            declared_parameters: parameters.declared_parameters.into(),
            ..Default::default()
        }
        .boxed(),
        // A rest alias's list is no rest list of the function's own (`rest_alias`).
        rest: options.rest_override
            || options.defaults.is_some_and(|value| value.rest.is_some()) != rest_alias,
        simple_parameters: parameters.simple_parameters,
        ..identity
    }
}

/// Assembles the function's record from its compiled frame and code and its plan.
pub(in crate::compile) fn function_record(
    mut function: FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    plan: FunctionPlan,
    parameter_end_pc: u32,
) -> BcFunction {
    let arguments_slot = read_arguments_slot(&function, source.id, plan.arguments.slot);
    let rest_alias = plan.body.rest_alias.is_some();
    let unaliased_arguments = plan.parameters.promotion.unaliased_arguments;
    let settled = settled_code_record(&mut function);
    let identity = function_identity_record(&mut function, source, &plan, settled);
    let header = parameter_record(
        &mut function,
        source,
        (plan.params.len(), rest_alias),
        plan.parameters,
        parameter_end_pc,
        identity,
    );
    BcFunction {
        parameter_eval_arguments_error: function.parameters.eval_arguments_error,
        unaliased_arguments,
        rest_alias: rest_alias && arguments_slot.is_some(),
        arguments_slot,
        locals: function.locals.len() as u16,
        local_atoms: function.locals.clone().into(),
        environment_atoms: plan.environment_atoms,
        declared_functions: crate::heap::ThinBoxSlice::from_slice(&plan.names.declared_functions),
        local_registers: function.promoted_local_layout().into(),
        lexical_atoms: plan.body.atoms.into(),
        binding_sites: function.records.binding_sites.into(),
        source_positions: function.source_positions.freeze(),
        code: function.code,
        wide: function.wide,
        registers: function.regs.max_reg,
        handlers: function.records.handlers.into(),
        ..header
    }
}
