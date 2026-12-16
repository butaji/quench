//! ProgramStore: the tiers handed to a Wasm entry.

use super::*;

/// The tiers of a Wasm entry made where no compile is (`wasm_activation::offer_entry`): the lane's.
/// They count the entry as the general loop's tiers do, and hand a compile it makes due to the
/// general loop, which makes it at the same call (`Compile::Leave`).
pub struct HandoffTiers<'a> {
    pub store: &'a mut ProgramStore,
    pub program: ProgramId,
}

impl crate::staged::wasm_activation::WasmEntryTiers for HandoffTiers<'_> {
    type Code = Rc<crate::vm::engine_types::CompiledProgram>;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn whole(&mut self, function: u32) -> Option<Self::Code> {
        self.store
            .compiled(self.program)
            .flatten()
            .filter(|compiled| compiled.has_function(function as usize))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_module_work(&mut self) -> bool {
        self.store.note_wasm_module_entry(self.program)
    }

    fn compile_whole(&mut self) -> crate::staged::wasm_activation::Compile {
        crate::staged::wasm_activation::Compile::Leave
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn root(&mut self, function: u32) -> Option<Self::Code> {
        self.store.wasm_tier_containing(self.program, function)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn root_admissible(&mut self, function: u32) -> bool {
        self.store.wasm_root_admissible(self.program, function)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_root_entry(&mut self, function: u32) -> bool {
        self.store
            .note_wasm_root_entry(self.program, function, true)
    }

    fn compile_root(&mut self, _function: u32) -> crate::staged::wasm_activation::Compile {
        crate::staged::wasm_activation::Compile::Leave
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_fallback(&mut self, function: u32) {
        self.store
            .has_compiled_function_or_note_fallback(self.program, function as usize);
    }
}
