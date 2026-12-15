//! Methods of the core's engine types that run engine code; the core calls them through
//! `quench_runtime::vm::engine_calls2`.
#[cfg(feature = "jit")]
use crate::aot_image::{self, ImageTarget};
#[allow(unused_imports)]
use crate::compiled_prelude::*;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use quench_runtime::vm::engine_types::{AheadImages, LaneView};

#[quench_macros::ext(AheadImagesLifted160)]
impl AheadImages {
    /// The image of `program`, lowered under its closed-world facts for this process's CPU, which
    /// runs it (`NativeTarget::host`).
    #[cfg(feature = "jit")]
    #[inline]
    pub fn compile(program: &ResidualProgram) -> Result<Self, String> {
        let facts = quench_runtime::compile::aot_facts::analyze(program);
        let image = aot_image::lower(program, &facts, &ImageTarget::host())?;
        Ok(Self {
            facts: std::cell::OnceCell::from(facts),
            ..Self::of(image)
        })
    }

    /// The image of Wasm program `id` (`aot_image::lower_wasm`), planned from the module's binding types.
    #[inline]
    pub fn compile_wasm(
        vm: &Vm,
        id: ProgramId,
        program: &ResidualProgram,
        bindings: &[quench_runtime::WasmBindingType],
    ) -> Result<Self, String> {
        #[cfg(feature = "jit")]
        {
            Ok(Self::of(aot_image::lower_wasm(vm, id, program, bindings)?))
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (vm, id, program, bindings);
            Err("ahead Wasm image lowering requires the jit feature".into())
        }
    }
}

#[quench_macros::ext(LaneViewLifted648)]
impl LaneView {
    /// Retires field hints and native bodies (and plans) that name shape IDs when compaction renumbers them.
    pub fn invalidate_shape_bindings(&self, codes: &mut quench_runtime::vm::tier_machine::Codes) {
        // SAFETY: no lane body runs during a collection.
        let names_shapes = self
            .installed()
            .filter(|live| live.method.lease().is_some_and(|method| method.names_shapes))
            .map(|live| live.tier_prologue);
        if let Some(tier_prologue) = names_shapes {
            // SAFETY: as `claim_for_tier`; no lane body or handler runs during a collection,
            // and no method borrower is held.
            unsafe { self.restore_prologue(tier_prologue) };
            self.retire_body(codes);
        }
        self.tier().retired.borrow_mut().clear();
        self.clear_hints(&self.field_records);
        self.clear_name_hints();
        for site in &self.loops {
            let names_shapes = {
                let tier = site.tier.borrow();
                // A compile under way names shape ids, which the compaction renumbers.
                if let Some(work) = tier.memo.work() {
                    crate::compiled::pending_osr_ref(&*work.pending).retire_named_shapes();
                }
                tier.code()
                    .and_then(|publication| publication.lease())
                    .is_some_and(|code| !code.facts.shape_dependencies.is_empty())
            };
            if names_shapes {
                site.tier.borrow_mut().retire_code(codes, site.code_id());
            }
        }
    }
}
