//! The Wasm tiers as specializers of the interpreter onto one program (`vm::specializer`). The
//! u-jit's Cranelift body and entry (`Analysis::build_function`, `build_entry`), the b-jit's
//! stitched rows (`stitched_entry`, which runs `wasm_stitch::stitch`) and the AOT image's named
//! rows (`WasmTierChoice::Image`) are the publications. The callers keep their drivers,
//! their order and their fallbacks: a failed specialization is an `Err`, which they read as the
//! function running in the interpreter (or as a callee without an entry).

use super::*;
use quench_runtime::bitset::BitSet;
use quench_runtime::vm::specializer::Specializer;
pub mod command;

/// The tier a Wasm function is specialized for, with the inputs that tier reads.
pub enum WasmTierChoice<'s, 'a> {
    /// The u-jit: a Cranelift body and entry, compiled later (`compile_built_functions`).
    Optimizing {
        analysis: &'s Analysis<'a>,
        isa: &'s dyn quench_emit::codegen::isa::TargetIsa,
        guarded: bool,
        fixed_base: Option<i32>,
        diagnostics: Diagnostics,
        entry: command::Entry<'s>,
    },
    /// The b-jit: the function's stitched rows, which are its entry (`stitched_entry`).
    Baseline {
        analysis: &'s Analysis<'a>,
        memory_slot: Option<u32>,
        entry_cells: &'s [std::cell::Cell<usize>],
        callable: &'s BitSet,
    },
    /// The AOT image's rows: the function stitched under the image's `naming` (its symbols, not this
    /// process's cells), with `symbolic` naming the absolute words whose values the image fills.
    Image {
        analysis: &'s Analysis<'a>,
        memory_slot: Option<u32>,
        naming: wasm_world::Naming<'s>,
        symbolic: &'s dyn Fn(u64) -> bool,
    },
}

/// One Wasm function of one program, to be specialized for `tier`.
pub struct WasmSpecializer<'s, 'a> {
    /// The function's index in the program.
    pub index: usize,
    /// Every function's interface plan (`Plan::interface`), which callers read.
    pub plans: &'s [Option<Plan>],
    /// The function's full plan, which its compilation reads.
    pub full_plan: &'s Plan,
    /// The function's indirect reference sites: (pc, cache site id).
    pub reference_site_ids: &'a [(usize, usize)],
    /// The gate's proof that this function's Wasm compile may run (`UnitKind::Wasm`, minted by `specialize`).
    pub admitted: super::admission::CompiledUnit,
    pub tier: WasmTierChoice<'s, 'a>,
}

/// What a Wasm specialization publishes.
pub enum WasmResidual {
    /// The Cranelift body and entry of the function, not yet compiled to code.
    Compiled(Box<ir::Function>, Box<ir::Function>),
    /// The function's stitched rows: its whole entry, in the `WasmEntry` ABI.
    Rows(Vec<u8>),
    /// The image's rows, with the value of each absolute word they name (`symbolic`).
    Named(Vec<u8>, Vec<(usize, u64)>),
}

/// The gate's proof that a Wasm function's specialization may run (`UnitKind::Wasm`).
pub fn wasm_admission() -> Option<super::admission::CompiledUnit> {
    super::admission::specialize(super::admission::UnitRequest {
        kind: super::admission::UnitKind::Wasm,
        facts: Default::default(),
    })
    .compiled()
}

impl Specializer for WasmSpecializer<'_, '_> {
    type Residual = WasmResidual;

    fn specialize(self, program: &ResidualProgram) -> Result<Self::Residual, String> {
        let Self {
            index,
            plans,
            full_plan,
            reference_site_ids,
            tier,
            admitted: _admission,
        } = self;
        let _ = program;
        match tier {
            WasmTierChoice::Optimizing {
                analysis,
                isa,
                guarded,
                fixed_base,
                diagnostics,
                entry,
            } => optimizing_residual(
                analysis,
                isa,
                (index, plans, full_plan),
                (guarded, fixed_base, diagnostics),
                entry,
                reference_site_ids,
            ),
            stitched => stitched_residual(stitched, index, plans, full_plan, reference_site_ids),
        }
    }
}

/// The publication of a tier whose function is stitched into rows: the b-jit's, or the AOT image's.
fn stitched_residual(
    tier: WasmTierChoice<'_, '_>,
    index: usize,
    plans: &[Option<Plan>],
    full_plan: &Plan,
    reference_site_ids: &[(usize, usize)],
) -> Result<WasmResidual, String> {
    match tier {
        WasmTierChoice::Baseline {
            analysis,
            memory_slot,
            entry_cells,
            callable,
        } => baseline_residual(
            analysis,
            index,
            (plans, entry_cells, callable),
            memory_slot,
            (full_plan, reference_site_ids),
        ),
        WasmTierChoice::Image {
            analysis,
            memory_slot,
            naming,
            symbolic,
        } => image_residual(
            analysis,
            index,
            (plans, full_plan),
            memory_slot,
            (naming, symbolic),
        ),
        WasmTierChoice::Optimizing { .. } => unreachable!("the u-jit publishes in `specialize`"),
    }
}

/// The u-jit's publication: the function's body, then its entry, in the order the u-jit driver
/// always built them.
fn optimizing_residual(
    analysis: &Analysis<'_>,
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    (index, plans, full_plan): (usize, &[Option<Plan>], &Plan),
    (guarded, fixed_base, diagnostics): (bool, Option<i32>, Diagnostics),
    provision: command::Entry<'_>,
    reference_site_ids: &[(usize, usize)],
) -> Result<WasmResidual, String> {
    let body = analysis.build_function(
        isa,
        index,
        full_plan,
        plans,
        guarded,
        fixed_base,
        reference_site_ids,
        diagnostics,
    );
    let plan = plans
        .get(index)
        .and_then(Option::as_ref)
        .ok_or_else(|| format!("function {index} has no plan"))?;
    let memory = MemoryArguments::of(fixed_base, guarded);
    let entry = match provision {
        command::Entry::Vm => analysis.build_entry(isa, index, plan, memory),
        command::Entry::Process(binding) => binding.entry(isa, plan, memory),
    };
    let body = body.ok_or_else(|| format!("function {index} does not build a body"))?;
    Ok(WasmResidual::Compiled(Box::new(body), Box::new(entry)))
}

/// The b-jit's publication: the function's stitched rows, which are its whole entry.
fn baseline_residual(
    analysis: &Analysis<'_>,
    index: usize,
    (plans, entry_cells, callable): (&[Option<Plan>], &[std::cell::Cell<usize>], &BitSet),
    memory_slot: Option<u32>,
    (full_plan, reference_site_ids): (&Plan, &[(usize, usize)]),
) -> Result<WasmResidual, String> {
    stitched_entry(
        analysis,
        index,
        (plans, entry_cells, callable),
        memory_slot,
        (full_plan, reference_site_ids),
    )
    .map(WasmResidual::Rows)
    .ok_or_else(|| format!("function {index} does not stitch"))
}

/// The image's publication: the function's rows under the image's naming, with the value of each
/// absolute word they name.
fn image_residual(
    analysis: &Analysis<'_>,
    index: usize,
    (plans, full_plan): (&[Option<Plan>], &Plan),
    memory_slot: Option<u32>,
    (naming, symbolic): (wasm_world::Naming<'_>, &dyn Fn(u64) -> bool),
) -> Result<WasmResidual, String> {
    let function = analysis
        .code
        .function_get(index)
        .ok_or_else(|| format!("function {index} is not in the program"))?;
    let returns = plans
        .get(index)
        .and_then(Option::as_ref)
        .ok_or_else(|| format!("function {index} has no plan"))?
        .result
        .is_some();
    let (code, named) = analysis
        .with_world(function, full_plan, memory_slot, naming, |world| {
            wasm_stitch::stitch_naming(
                function,
                usize::from(function.params),
                returns,
                world,
                symbolic,
            )
        })
        .ok_or_else(|| format!("function {index} does not stitch"))?;
    Ok(WasmResidual::Named(code, named))
}
