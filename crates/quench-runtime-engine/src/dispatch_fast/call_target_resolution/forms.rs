//! The call forms and window shape of a resolved target: which calls it admits, from its body's
//! shape and its activation.

use super::*;

/// The `this` binding a target's calls take: lexical for an arrow, the caller's receiver for an
/// arrow without a captured `this`, else by strictness.
pub(super) fn this_binding(lexical_this: Option<Option<Value>>, strict: bool) -> ThisBinding {
    match lexical_this {
        Some(Some(_)) => ThisBinding::Lexical,
        Some(None) => ThisBinding::CallerReceiver,
        None if strict => ThisBinding::Strict,
        None => ThisBinding::Sloppy,
    }
}

/// The window words a target's activation needs: its registers, and for an environment activation
/// its environment, locals and parameters (its window also holds the values passed, at most one per
/// parameter).
pub(super) fn window_room(
    body: &quench_runtime::bytecode::Function,
    environment: bool,
) -> Option<u16> {
    u16::try_from(fill_room::<SCRIPT_FILL_BLOCK>(
        usize::from(body.registers)
            + if environment {
                usize::from(WINDOW_LOCALS) + usize::from(body.locals) + usize::from(body.params)
            } else {
                0
            },
    ))
    .ok()
}

/// The call forms a target admits (`TARGET_CONSTRUCTS` and its siblings), from the body's shape
/// and its activation facts.
pub(super) fn call_forms(
    code: &ResidualProgram,
    body: &quench_runtime::bytecode::Function,
    plan: &quench_runtime::bytecode::CallPlan,
    site: CallSite,
    shape: TargetBody,
    facts: ActivationFacts,
    lexical_this: Option<Option<Value>>,
) -> u8 {
    construct_forms(code, body, plan, site, shape, facts)
        | (u8::from(body.rest_view()) * TARGET_REST_VIEW)
        | rest_forms(body, plan, lexical_this)
        | (u8::from(
            lexical_this.is_some() && body.arrow_reads_implicit_bindings(code, site.function),
        ) * TARGET_READS_IMPLICIT)
        | (u8::from(facts.settles_in_environment) * TARGET_SETTLES_IN_ENVIRONMENT)
}

/// The forms of a construction: `TARGET_CONSTRUCTS`, `TARGET_CONSTRUCTS_IN_ENVIRONMENT` and
/// `TARGET_INITIALIZES`. A construction
/// activates in place (`activate_in_lane`), which gathers no rest, and completes across programs as
/// a call does (`Completion::CrossConstructs`); a forwarding one runs its program's keeping
/// construction (`construct_keeping_activation_in_lane`), which another program's caller does not.
/// An environment activation's window binds `this` alone, which leaves a body or arrow that reads
/// `new.target` or another binding a frame (`Function::construct_reads_bindings_beside_this`).
fn construct_forms(
    code: &ResidualProgram,
    body: &quench_runtime::bytecode::Function,
    plan: &quench_runtime::bytecode::CallPlan,
    site: CallSite,
    shape: TargetBody,
    facts: ActivationFacts,
) -> u8 {
    let environment = facts.environment;
    let constructs = shape.constructs
        && !(environment && body.construct_reads_bindings_beside_this(code))
        && !facts.settles
        && !body.rest
        && !(site.cross && plan.keeps_arguments);
    (u8::from(constructs) * TARGET_CONSTRUCTS)
        | (u8::from(constructs && environment) * TARGET_CONSTRUCTS_IN_ENVIRONMENT)
        | initializes_form(body, shape, site, facts)
}

/// The `TARGET_INITIALIZES` form: a construction that initializes the body's `this` fields in place,
/// which a plain activation of a body that gathers no rest takes.
fn initializes_form(
    body: &quench_runtime::bytecode::Function,
    shape: TargetBody,
    site: CallSite,
    facts: ActivationFacts,
) -> u8 {
    u8::from(shape.initializes && !facts.environment && !facts.settles && !site.cross && !body.rest)
        * TARGET_INITIALIZES
}

/// The form of a rest parameter: `TARGET_GATHERS_KEEPING` where its values are gathered in the
/// keeping form.
fn rest_forms(
    body: &quench_runtime::bytecode::Function,
    plan: &quench_runtime::bytecode::CallPlan,
    lexical_this: Option<Option<Value>>,
) -> u8 {
    u8::from(
        body.rest
            && (plan.keeps_arguments
                || plan.legacy_reflection
                || (lexical_this.is_none() && !body.strict)),
    ) * TARGET_GATHERS_KEEPING
}
