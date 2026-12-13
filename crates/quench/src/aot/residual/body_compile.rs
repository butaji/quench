//! One residual definition compiled as it is emitted (`memory::build`): its leaves spliced in, then compiled at the
//! level its size takes (`tier_policy::RESIDUAL_LARGE_BODY_INSTRUCTIONS`).
use quench_layers::engine::closed_code::ir::{self, TargetIsa};
use quench_runtime::vm::jit_backend::CompileLevel;
use quench_runtime::vm::jit_backend::code_sites::CodeSites;
use quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode;

/// A definition compiled as it was emitted (`build`): its declaration index, symbol, code and call sites.
pub(super) struct Compiled {
    pub(super) index: usize,
    pub(super) name: String,
    pub(super) code: RelocatableCode,
    pub(super) sites: CodeSites,
    /// The alignment the code requires of its placement (Cranelift's `min_alignment`).
    pub(super) alignment: usize,
}

/// Definition `index`'s `function`, the leaves before it spliced in (`LeafSplicer`), compiled for `isa`.
pub(super) fn compiled(
    splicer: &mut quench_layers::engine::LeafSplicer<'_>,
    index: usize,
    name: String,
    function: ir::Function,
    isa: &dyn TargetIsa,
) -> Result<Compiled, String> {
    use quench_runtime::vm::jit_backend::NativeCompileRejection::Relocations;
    let function = splicer.splice(index, function)?;
    // The emission and the compiles before left free pages behind: they go before this compile's scratch comes in, so
    // the build peaks at its largest compile, not at the sum of them.
    super::memory::release_compiler_pages();
    let large_isa = large_isa(&function);
    let isa = large_isa.as_deref().unwrap_or(isa);
    let (code, sites, alignment) = quench_runtime::vm::jit_backend::compile_function(
        function,
        isa,
        None,
        |compiled, function| {
            let code = RelocatableCode::extract(compiled, function).ok_or(Relocations)?;
            Ok((
                code,
                CodeSites::of(compiled).ok_or(Relocations)?,
                compiled.buffer.min_alignment as usize,
            ))
        },
    )
    .map_err(|rejection| format!("a function Cranelift rejects: {}", rejection.reason()))?;
    Ok(Compiled {
        index,
        name,
        code,
        sites,
        alignment,
    })
}

/// The one-pass compiler a body over `tier_policy::RESIDUAL_LARGE_BODY_INSTRUCTIONS` compiles with; `None` for any other.
fn large_isa(function: &ir::Function) -> Option<std::sync::Arc<dyn TargetIsa>> {
    let large = function.dfg.num_insts()
        > quench_runtime::vm::tier_policy::RESIDUAL_LARGE_BODY_INSTRUCTIONS;
    large
        .then(|| quench_runtime::vm::jit_backend::target_isa_level(CompileLevel::Large))
        .flatten()
}
