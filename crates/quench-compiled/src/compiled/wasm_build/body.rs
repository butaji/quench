//! Building one function's Cranelift body from its request: its builder, emitter and instructions.

use super::*;

/// Emits `request`'s function body into a Cranelift function, or `None` when it falls off its end.
pub(super) fn build_body(request: BodyRequest<'_>) -> Option<ir::Function> {
    let (analysis, plan, index) = (request.analysis, request.plan, request.index);
    let function = &analysis.code.function(index);
    let memory = MemoryArguments::of(request.fixed_base, request.guarded);
    let mut func = body_function(index, memory, plan);
    let mut builder_context = quench_runtime::vm::jit_backend::builder::take_context();
    let mut builder = FunctionBuilder::new(&mut func, &mut builder_context);
    let (parameters, base, length) = enter_body(&mut builder, memory, request.fixed_base);
    let (instructions, selectors, unrolled) = body_instructions(function, plan, analysis.unrolls);
    let mut emitter = body_emitter(BodyEmitterParts {
        regions: alias_regions(&mut builder),
        builder,
        analysis,
        context: parameters[0],
        guarded: request.guarded,
        plan,
        plans: request.plans,
        reference_site_ids: request.reference_site_ids,
        diagnostics_enabled: request.diagnostics_enabled,
        base,
        length,
        grows: function_grows_memory(analysis, index),
        memory,
        call_conv: request.isa.default_call_conv(),
        instructions: &instructions,
        selectors,
        unrolled,
    });
    if emit_body(&mut emitter, function, &parameters) {
        return None;
    }
    finish_body(emitter, function, request.isa);
    quench_runtime::vm::jit_backend::builder::keep_context(builder_context);
    #[cfg(feature = "test-support")]
    BUILT_BODIES.with(|built| built.borrow_mut().push((index, func.display().to_string())));
    Some(func)
}

/// The Cranelift function of `index` with the signature of `plan`, before its body is emitted.
fn body_function(index: usize, memory: MemoryArguments, plan: &Plan) -> ir::Function {
    ir::Function::with_name_signature(
        UserFuncName::User(function_name(index)),
        internal_signature(memory, &plan.params, plan.result, BODY_CALL_CONV),
    )
}

/// Whether function `index` may grow the memory; a function past the analysis's bound is taken to.
fn function_grows_memory(analysis: &Analysis<'_>, index: usize) -> bool {
    index >= analysis.grows_memory.len() || analysis.grows_memory.contains(index)
}
