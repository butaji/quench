//! The loop job an OSR region compiles from: the facts and inputs its lowering reads, and the steps that stage them.

use super::*;

/// Everything a loop region's lowering reads, owned: it reads nothing of the VM, so it runs on
/// the code generator's thread (`ResidualProgram::detached` for the program).
pub(super) struct LoopJob {
    /// The gate's proof that this loop's region may compile (minted by the caller of `start_osr_region`).
    pub(super) admitted: super::super::admission::CompiledUnit,
    pub(super) program: quench_runtime::bytecode::DetachedProgram,
    pub(super) plans: Vec<LoopInput>,
    pub(super) fields: Vec<Option<Vec<NativeFieldLoad>>>,
    pub(super) facts: LoopFacts,
    pub(super) isa: std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>,
    pub(super) function_id: u32,
    pub(super) helpers: LaneHelpers,
    pub(super) views: super::super::ElementViews,
    pub(super) tiers: &'static Tiers,
    /// The names method caches held at the start, and the code's invalidation word, in a
    /// specialized run (`VmFacts::held_atoms`).
    pub(super) held: Option<(quench_runtime::vm::method_cache::AtomBits, usize)>,
    /// The names method caches held and the program's constants at the start, and the code's
    /// invalidation word, where the region folds Stable facts (`Division::Online`).
    pub(super) online: Option<(
        quench_runtime::vm::method_cache::AtomBits,
        Vec<quench_runtime::value::Value>,
        usize,
    )>,
}
impl LoopJob {
    /// Lowers the first plan that lowers (the inlined unit before the function's own) and
    /// compiles its code; `None` where none lowers.
    pub(super) fn run(&self) -> Option<LoopLowered> {
        let held = self
            .held
            .as_ref()
            .map(|(names, invalidation)| super::super::HeldAtoms {
                names,
                invalidation: *invalidation,
            });
        let construct_plans =
            |function: u32, pc: u32| self.facts.construct_plans.get(&(function, pc)).cloned();
        let (index, lowered) = self.plans.iter().enumerate().find_map(|(index, plan)| {
            let tables = plan.tables.as_ref();
            let instanceofs = |constructor: quench_runtime::value::Value| {
                tables.and_then(|tables| tables.instanceof(constructor))
            };
            let names = |site: u16, atom| tables.and_then(|tables| tables.name(site, atom));
            let shape_stable = |shape: u32| tables.is_some_and(|tables| tables.shape_stable(shape));
            let own_constant = |atom| tables.and_then(|tables| tables.own_constant(atom));
            let root_constant = |pc: usize| tables.and_then(|tables| tables.root_constant(pc));
            let online = self.online.as_ref().filter(|_| tables.is_some()).map(
                |(atoms, constants, invalidation)| super::super::OnlineFacts {
                    method_cache_atoms: atoms,
                    invalidation: *invalidation,
                    constants,
                    instanceofs: &instanceofs,
                    shape_stable: &shape_stable,
                    names: Some(&names),
                    own_constant: &own_constant,
                    root_constant: &root_constant,
                },
            );
            super::super::lane_region::RegionSpecializer {
                admitted: self.admitted,
                number_reads: &plan.number_reads,
                int_entries: &self.facts.int_entries,
                number_entries: &self.facts.double_registers,
                string_entries: &self.facts.string_registers,
                typed_captures: &self.facts.typed_captures,
                int_captures: &self.facts.int_captures,
                typed_kinds: &self.facts.typed_kinds,
                function_id: self.function_id,
                unit: &plan.unit,
                helpers: self.helpers,
                fields: &self.fields,
                global_reads: &plan.global_reads,
                facts: VmFacts {
                    tiers: self.tiers,
                    held_atoms: held,
                    construct_plans: Some(&construct_plans),
                    online,
                    ..VmFacts::STATIC
                },
                generic: &plan.generic,
                direct: &plan.sites,
                frame_captures: &self.facts.frame_captures,
                isa: &*self.isa,
                entry_fields: &plan.entry_fields,
                plan: super::super::lane_region::RegionPlan {
                    entry_bounds: self.facts.entry_bounds,
                    coverage: super::super::lane_region::Coverage::Loop {
                        header: plan.span.0,
                        backedge: plan.span.1,
                        poll: true,
                    },
                    completion: super::super::lane_region::Completion::Body,
                    views: self.views,
                },
            }
            .specialize(&self.program)
            .ok()
            .filter(|lowered| {
                self.views == super::super::ElementViews::Dense || lowered.hoists_arrays
            })
            .map(|lowered| (index, lowered))
        })?;
        let header = self.plans[index].span.0 as u32;
        let (first, last) = self.plans[index].span;
        super::super::lane_facts::note_lane_compile(
            super::super::lane_facts::Lowers::Region,
            (last as usize).saturating_sub(first as usize) + 1,
            lowered.function.dfg.num_insts(),
        );
        super::super::residuals::report_clif(header, &lowered.function);
        let clif = native_dump_directory().map(|_| lowered.function.display().to_string());
        let code =
            compile_native_function(lowered.function, &*self.isa, REGION_CODE_BUDGET, |code| {
                Some(code.to_vec())
            });
        Some(LoopLowered {
            plan: index,
            stable: StableFacts {
                roots: Default::default(),
                ..lowered.stable
            },
            roots: lowered.stable.roots,
            clif,
            code,
        })
    }
}
