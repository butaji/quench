//! Building one function's Cranelift body from its request: its builder, emitter and instructions.

use super::*;

/// Emits `request`'s function body into a Cranelift function, or `None` when it falls off its end.
pub(super) fn build_body(request: BodyRequest<'_>) -> Option<ir::Function> {
    let (analysis, plan, index) = (request.analysis, request.plan, request.index);
    let function = &analysis.code.function(index);
    let memory = MemoryArguments::of(request.fixed_base, request.guarded);
    let mut func = body_function(index, memory, plan);
    let mut builder_context = quench_emit::jit_backend::builder::take_context();
    let mut builder = Builder::new(&mut func, &mut builder_context);
    let (parameters, base, length) = enter_body(&mut builder, memory, request.fixed_base);
    let (instructions, selectors, unrolled) = body_instructions(function, plan, analysis.unrolls);
    let float_views = float_read_views(function, plan, &instructions);
    let regions = alias_regions(&mut builder);
    let call_conv = request.isa.default_call_conv();
    builder.set_callout_call_conv(call_conv);
    let emitter = body_emitter(BodyEmitterParts {
        regions, body: emitter_body(builder, parameters[0], analysis, float_views), analysis,
        guarded: request.guarded, plan, plans: request.plans,
        reference_site_ids: request.reference_site_ids, diagnostics: request.diagnostics, base,
        length, grows: function_grows_memory(analysis, index), memory, call_conv,
        instructions: &instructions, selectors, unrolled,
    });
    if !emit_and_finish(emitter, function, &parameters, request.isa) {
        return None;
    }
    keep_small_builder_context(builder_context, &func);
    #[cfg(feature = "test-support")]
    record_built_body(index, &func);
    Some(func)
}

/// Lowers `function` into `emitter` and finalizes its IR; `false` when execution falls off its end.
fn emit_and_finish(
    mut emitter: Emitter<'_, '_>,
    function: &Function,
    parameters: &[ir::Value],
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
) -> bool {
    if emit_body(&mut emitter, function, parameters) {
        return false;
    }
    finish_body(emitter, function, isa);
    true
}

#[cfg(feature = "test-support")]
fn record_built_body(index: usize, func: &ir::Function) {
    BUILT_BODIES.with(|built| built.borrow_mut().push((index, func.display().to_string())));
}

/// Drops `context` instead of caching it in thread-local storage after a monolithic body.
fn keep_small_builder_context(
    context: quench_emit::FunctionBuilderContext,
    func: &ir::Function,
) {
    if func.dfg.num_insts() <= WASM_LARGE_CONTEXT_DROP_INSTS {
        quench_emit::jit_backend::builder::keep_context(context);
    }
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
