//! The direct callee a call site names and the block a typed native result returns into.

use super::*;

/// The direct site of a call: its owned callee, else the single proven arm's.
pub(super) fn direct_site<'a>(
    owned: Option<&'a DirectCallee>,
    arms: &[ProvenCall],
) -> Option<DirectSite<'a>> {
    let proven = arms.first().copied().filter(|_| arms.len() == 1);
    owned
        .map(DirectSite::Owned)
        .or(proven.map(DirectSite::Proven))
}

impl Lowering<'_, '_> {
    /// The type a call at `pc` returns as a typed native result, with the block it returns into; none
    /// where the call returns or constructs, or has no callee, or its observed result is untyped.
    pub(super) fn typed_return_block(
        &mut self,
        pc: usize,
        site: quench_runtime::staged::Invocation,
        has_callee: bool,
    ) -> Option<(Type, ir::Block)> {
        if has_callee
            && !site.returns
            && !site.constructs()
            && let Some(ty) = self
                .inputs
                .observed
                .at(pc)
                .filter(|ty| self.typed_native_result(pc, *ty))
        {
            let returned = self.builder.create_block();
            self.builder.append_block_param(returned, types::I64);
            return Some((ty, returned));
        }
        None
    }
}
