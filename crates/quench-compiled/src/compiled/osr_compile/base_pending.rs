//! A loop region compiled by BaseJIT: the facts its rows fold, its body (`fast_pending`), and the
//! field-site table its rows read (`loop_fields`).

use super::*;
use crate::compiled::Refusal;
use crate::compiled::base_region::arg_facts::{ArgFacts, Forget};

/// The loop region's compile from the facts it starts with, routed to `Depth::Full` (Cranelift u-jit) or
/// `Depth::Stencil` (BaseJIT rows).
pub fn loop_pending(mut input: LoopCompile<'_>) -> Result<PendingOsrRegion, Refusal> {
    // No run-time compile without the JIT: only image bodies run natively.
    if !cfg!(feature = "jit") || quench_emit::jit_backend::target_isa().is_none() {
        return Err(Refusal::NoJit);
    }
    if input.target == quench_rows::depth::Depth::Full {
        return super::full_pending::loop_full_pending(input);
    }
    let facts = LoopFacts::of(&mut input);
    known_pending(input, facts)
}

/// The facts a loop region's compile folds into its code, owned until the `Known` borrows them.
struct LoopFacts {
    invalidation: Invalidation,
    globals: Option<quench_runtime::vm::global_facts::GlobalReads>,
    /// The field sites' loads (`loop_fields`), with the stores that follow a read's loads.
    fields: Vec<Option<Vec<std::rc::Rc<NativeFieldLoad>>>>,
    shapes: Vec<super::super::base_region::function::ShapeProto>,
    constants: Vec<quench_runtime::value::Value>,
}

impl LoopFacts {
    /// The facts `input`'s region and program hold at the start of its compile.
    fn of(input: &mut LoopCompile<'_>) -> Self {
        let globals = input.globals.take();
        let mut fields = loop_fields(input.region, input.observation);
        stored_after_reads(input.region.instructions(), &mut fields);
        Self {
            invalidation: Invalidation::default(),
            globals,
            fields,
            shapes: loop_shapes(input.region, input.observation),
            constants: loop_constants(input.program),
        }
    }
}

/// The constants a non-Number `LoadConst` row writes as they are (`base_region::decode::value_row`):
/// only immediate constants are valid without a runtime dependency.
fn loop_constants(program: &ResidualProgram) -> Vec<quench_runtime::value::Value> {
    program
        .constants
        .iter()
        .map(|constant| {
            super::super::facts::immediate(constant)
                .unwrap_or(quench_runtime::value::Value::DELETED)
        })
        .collect()
}

/// Builds BaseJIT's `Known` facts over `facts` and runs `fast_pending` on them.
fn known_pending(
    mut input: LoopCompile<'_>,
    facts: LoopFacts,
) -> Result<PendingOsrRegion, Refusal> {
    let reads = field_reads(&facts.fields, input.reads);
    let filled = |site: u16| !reads(site).is_empty();
    let stored = input.stores;
    let filled = stored.then_some(&filled as &dyn Fn(u16) -> bool);
    let reads = stored.then_some(&reads as &dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>);
    let known = super::super::base_region::Known {
        program: input.program,
        stores: input.stores,
        reads,
        adds: None,
        constants: &facts.constants,
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: filled,
        globals: facts.globals.as_ref(),
        stitch: &input.tiers.stitch,
        classes: &[],
        guards: &[],
        shapes: &facts.shapes,
    };
    let _unit_calls = std::mem::take(&mut input.calls.direct);
    fast_pending(
        input.region,
        input.views,
        known,
        input.observation,
        input.helpers,
        (input.function_id, input.calls, facts.invalidation),
    )
}

/// The loads a field site's read holds, by site: the loads `fields` keeps for the region's own field uses, else
/// what the site's cache entries prove now (`live`).
fn field_reads<'a>(
    fields: &'a [Option<Vec<std::rc::Rc<NativeFieldLoad>>>],
    live: &'a dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>,
) -> impl Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>> + 'a {
    move |site| {
        fields
            .get(usize::from(site))
            .cloned()
            .flatten()
            .filter(|loads| !loads.is_empty())
            .unwrap_or_else(|| live(site))
    }
}

/// The BaseJIT tier's code for `region`, or why it builds none: only BaseJIT builds loop regions, so a u-jit or
/// inlining region is refused (`Refusal::NoTier`).
/// Its small monomorphic calls run as their callees' rows (`calls`, the function's and the realm's they were found in).
fn fast_pending(
    region: &LoopRegion,
    views: Option<super::super::ElementViews>,
    known: super::super::base_region::Known,
    observation: &Observation,
    helpers: LaneHelpers,
    (function, calls, invalidation): (u32, RegionCalls, Invalidation),
) -> Result<PendingOsrRegion, Refusal> {
    if region.inlining.is_some() {
        return Err(Refusal::NoTier);
    }
    let registers = known.program.function(function as usize).registers;
    let body = base_body(
        region,
        views,
        known,
        observation,
        helpers,
        (function, registers),
        &calls,
    )?;
    Ok(base_pending(
        region,
        observation,
        body,
        registers,
        calls,
        invalidation,
    ))
}

/// BaseJIT's body for `region` over `known` (`build_region`), or why it declines the region.
#[allow(clippy::too_many_arguments)]
fn base_body(
    region: &LoopRegion,
    views: Option<super::super::ElementViews>,
    known: super::super::base_region::Known,
    observation: &Observation,
    helpers: LaneHelpers,
    (function, registers): (u32, u16),
    calls: &RegionCalls,
) -> Result<Body, Refusal> {
    let spec = BodySpec {
        loops: None,
        function,
        registers,
        known,
        realm: Some(calls.realm.share()),
        // A loop region is no function's entry: no caller's proof keys it, so it is always the generic body.
        key: ArgFacts::forget(Forget::Entry),
        // A loop's int32 failures are its feedback (`kinds`), which `row_widened` reads; no leave list.
        widened: &[],
        seen: &observation.entry_types,
        kinds: &observation.operand_specializations,
        typed: &observation.typed_rows,
        observed_args: &[],
        param_registers: &[],
    };
    // SAFETY: `calls` was made of the call sites' records this compile (`Vm::region_calls`), whose entry cells are live.
    unsafe { build_region(region, &spec, views, &calls.callees, helpers) }
}

/// The pending region of BaseJIT's `body`: its code, its calls and its facts, all ready at once.
fn base_pending(
    region: &LoopRegion,
    observation: &Observation,
    mut body: Body,
    registers: u16,
    calls: RegionCalls,
    invalidation: Invalidation,
) -> PendingOsrRegion {
    let calls = base_call_code(region, calls, &mut body, registers, invalidation);
    let facts = base_facts(observation, &mut body, &calls);
    PendingOsrRegion {
        code: ready_lowered(body.rows, body.code, body.certificate),
        watch: Rc::new(quench_runtime::code_dependencies::PublishedCode::new(())),
        header: region.header,
        crossing: if body.bare {
            super::super::Crossing::Bare
        } else {
            super::super::Crossing::Lean
        },
        resumes: body.resumes,
        entry_facts: body.entry,
        proven_entry: body.proven_entry,
        facts,
        call_frame: (registers, calls.invalidation.clone()),
        calls: Some(calls),
        directs: Vec::new(),
    }
}

/// The calls of BaseJIT's `body`: the callees the loop's header-to-backedge span holds, with the frames and
/// records the body owns, and the call state they run under.
fn base_call_code(
    region: &LoopRegion,
    calls: RegionCalls,
    body: &mut Body,
    registers: u16,
    invalidation: Invalidation,
) -> CallCode {
    let held = calls
        .callees
        .captured_identities(region.header as usize..=region.backedge as usize)
        .map(|(_, callee)| callee)
        .collect();
    let owned = (
        std::mem::take(&mut body.frames),
        calls.callees.owned,
        std::mem::take(&mut body.records),
    );
    CallCode {
        held,
        ..CallCode::of(owned, registers, invalidation)
    }
}

/// The facts of BaseJIT's `body`: its Stable facts, moved out of it, the calls' direct callees, and the shape ids its
/// rows embed beside the observation's (`Body::named_shapes`), which a compaction retires the code over.
fn base_facts(observation: &Observation, body: &mut Body, calls: &CallCode) -> OsrFacts {
    let mut facts = OsrFacts {
        local_views: std::mem::take(&mut body.local_views),
        stable: body.take_stable(),
        calls: LaneDependencies::of(std::iter::empty(), &calls.direct),
        ..OsrFacts::observed(observation)
    };
    facts.shape_dependencies.extend(body.named_shapes.iter());
    facts.shape_dependencies.sort_unstable();
    facts.shape_dependencies.dedup();
    facts
}

/// The lowering of a BaseJIT body, which is ready at once: its row table and its code.
fn ready_lowered(
    rows: String,
    code: Vec<u8>,
    certificate: quench_rows::residual::Certificate,
) -> quench_runtime::vm::native_code::OffThread<Option<LoopLowered>> {
    quench_runtime::vm::native_code::OffThread::ready(Some(LoopLowered {
        plan: 0,
        stable: StableFacts::default(),
        roots: Default::default(),
        clif: None,
        rows,
        certificate,
        code: Ok(code),
    }))
}

/// The loop's cached field reads, keyed by their field-cache site: the lane specializer's
/// field-site map, from the observation's descriptors.
pub(crate) fn loop_fields(
    region: &LoopRegion,
    observation: &Observation,
) -> Vec<Option<Vec<std::rc::Rc<NativeFieldLoad>>>> {
    let reads = region.field_reads().filter_map(|(offset, index)| {
        let Some(FieldLookup::Atom { cache_site, .. }) =
            region.instructions()[offset as usize].field_lookup()
        else {
            return None;
        };
        Some((
            usize::from(cache_site),
            observation.native_field_loads.get(index)?.clone(),
        ))
    });
    let stores = observation
        .store_loads
        .iter()
        .map(|(site, loads)| (usize::from(*site), loads.clone()));
    super::super::region_facts::flat_table(reads.chain(stores))
}
