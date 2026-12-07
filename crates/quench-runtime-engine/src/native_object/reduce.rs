//! The module before its declaration: the passes that shrink it, in the order each enables the next.
use super::{NativeData, NativeFunction};

/// Shrinks `functions` before they are declared: leaves spliced into their callers (`leaves`, which may call the
/// imports named in `safepoints`), identical bodies folded (`fold`), and what nothing reaches dropped (`prune`). Each
/// function's representative, by declaration index.
pub(super) fn reduce(
    functions: &mut [NativeFunction],
    data: &[NativeData],
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    safepoints: &[&str],
) -> Result<Vec<usize>, String> {
    super::leaves::inline_leaves(functions, isa, safepoints)?;
    let representatives = super::fold::fold(functions);
    super::prune::prune(functions, data);
    Ok(representatives)
}
