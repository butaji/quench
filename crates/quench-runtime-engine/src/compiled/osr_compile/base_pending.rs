//! A loop region compiled by BaseJIT: the facts its rows fold, its body (`fast_pending`), and the
//! field-site table its rows read (`loop_fields`).

use super::*;

/// The loop region's compile from the facts it starts with (`LoopFacts`), as BaseJIT's rows.
pub(super) fn loop_pending(mut input: LoopCompile<'_, '_>) -> Option<PendingOsrRegion> {
    if !cfg!(feature = "jit") {
        return None; // no run-time compile without the JIT: only image bodies run natively
    }
    let _isa = quench_runtime::vm::jit_backend::target_isa()?;
    let facts = LoopFacts::of(&mut input);
    known_pending(input, facts)
}

/// The facts a loop region's compile folds into its code, owned until the `Known` borrows them.
struct LoopFacts {
    invalidation: Invalidation,
    globals: Option<quench_runtime::vm::global_facts::GlobalReads>,
    /// The field sites' loads (`loop_fields`), with the stores that follow a read's loads.
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    shapes: Vec<super::super::base_region::function::ShapeProto>,
    constants: Vec<quench_runtime::value::Value>,
}

impl LoopFacts {
    /// The facts `input`'s region and program hold at the start of its compile.
    fn of(input: &mut LoopCompile<'_, '_>) -> Self {
        let globals = (input.base && input.region.inlining.is_none() && input.stores.is_some())
            .then(|| {
                (input.global_reads)(
                    &loop_unit(input.program.function(input.function_id as usize)),
                    GlobalTable::Base,
                )
            });
        let mut fields = loop_fields(input.region, input.observation);
        stored_after_reads(input.region.instructions(), &mut fields);
        Self {
            invalidation: Invalidation::default(),
            globals,
            fields,
            shapes: loop_shapes(input.region, input.observation),
            constants: loop_constants(input.program, input.online.take()),
        }
    }
}

/// The constants a non-Number `LoadConst` row writes as they are (`base_region::decode::value_row`):
/// the VM's own where the compile has them, else the immediates alone.
fn loop_constants(
    program: &ResidualProgram,
    online: Option<OsrOnline>,
) -> Vec<quench_runtime::value::Value> {
    online.map(|online| online.constants).unwrap_or_else(|| {
        program
            .constants
            .iter()
            .map(|constant| {
                super::super::facts::immediate(constant)
                    .unwrap_or(quench_runtime::value::Value::DELETED)
            })
            .collect()
    })
}

/// Builds BaseJIT's `Known` facts over `facts` and runs `fast_pending` on them.
fn known_pending(mut input: LoopCompile<'_, '_>, facts: LoopFacts) -> Option<PendingOsrRegion> {
    let reads = field_reads(&facts.fields);
    let filled = |site: u16| !reads(site).is_empty();
    let stored = input.stores.is_some();
    let filled = stored.then_some(&filled as &dyn Fn(u16) -> bool);
    let reads = stored.then_some(&reads as &dyn Fn(u16) -> Vec<NativeFieldLoad>);
    let known = super::super::base_region::Known {
        program: input.program,
        stores: input.stores,
        reads,
        adds: None,
        names: None,
        invalidation: Some(facts.invalidation.address()),
        constants: &facts.constants,
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: filled,
        globals: facts.globals.as_ref(),
        stitch: &input.tiers.stitch,
        classes: &[],
        shapes: &facts.shapes,
    };
    let _unit_calls = std::mem::take(&mut input.calls.direct);
    fast_pending(
        input.region,
        input.views,
        known,
        input.widened,
        input.observation,
        input.helpers,
        (input.function_id, input.calls, facts.invalidation),
        input.base,
    )
    .flatten()
}

/// The loads a field site's read holds, by site: the cached loads `fields` keeps, empty where it keeps none.
fn field_reads(
    fields: &[Option<Vec<NativeFieldLoad>>],
) -> impl Fn(u16) -> Vec<NativeFieldLoad> + '_ {
    move |site| {
        fields
            .get(usize::from(site))
            .cloned()
            .flatten()
            .unwrap_or_default()
    }
}

/// The BaseJIT tier's answer for `region`: `Some(code)` where it builds or (under `--b-jit`) declines the
/// region, `None` where Cranelift compiles it. A region BaseJIT builds skips Cranelift: every instruction has a lowering (`base_region::steps`).
/// Its small monomorphic calls run as their callees' rows (`calls`, the function's and the realm's they were found in).
fn fast_pending(
    region: &LoopRegion,
    views: super::super::ElementViews,
    known: super::super::base_region::Known,
    widened: &[usize],
    observation: &Observation<'_>,
    helpers: LaneHelpers,
    (function, calls, invalidation): (u32, RegionCalls, Invalidation),
    base: bool,
) -> Option<Option<PendingOsrRegion>> {
    // A u-jit region lowers in Cranelift. A b-jit region BaseJIT declines is declined here, in every mode: the default
    // mode compiles the site again as a u-jit region, from the u-jit region's own inputs (`loop_compile_in_lane`).
    if !base || region.inlining.is_some() {
        return Some(None);
    }
    let registers = known.program.function(function as usize).registers;
    let Some(body) = base_body(
        region,
        views,
        known,
        widened,
        observation,
        helpers,
        (function, registers),
        &calls,
    ) else {
        return Some(None);
    };
    Some(Some(base_pending(
        region,
        observation,
        body,
        registers,
        calls,
        invalidation,
    )))
}

/// BaseJIT's body for `region` over `known` (`build_region`), or `None` where it declines the region.
#[allow(clippy::too_many_arguments)]
fn base_body(
    region: &LoopRegion,
    views: super::super::ElementViews,
    known: super::super::base_region::Known,
    widened: &[usize],
    observation: &Observation<'_>,
    helpers: LaneHelpers,
    (function, registers): (u32, u16),
    calls: &RegionCalls,
) -> Option<Body> {
    let spec = BodySpec {
        function,
        registers,
        known,
        realm: Some(calls.realm),
        widened,
        seen: observation.entry_types,
        kinds: observation.operand_kinds,
        typed: observation.typed_rows,
    };
    // SAFETY: `calls` was made of the call sites' records this compile (`Vm::region_calls`), whose entry cells are live.
    unsafe { build_region(region, &spec, views, &calls.callees, helpers) }.ok()
}

/// The pending region of BaseJIT's `body`: its code, its calls and its facts, all ready at once.
fn base_pending(
    region: &LoopRegion,
    observation: &Observation<'_>,
    mut body: Body,
    registers: u16,
    calls: RegionCalls,
    invalidation: Invalidation,
) -> PendingOsrRegion {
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
    let calls = CallCode {
        held,
        ..CallCode::of(owned, registers, invalidation)
    };
    let facts = base_facts(observation, &mut body, &calls);
    PendingOsrRegion {
        code: ready_lowered(body.rows, body.code),
        watch: Rc::new(quench_runtime::code_dependencies::PublishedCode::new(())),
        header: region.header,
        crossing: if body.bare {
            super::super::Crossing::Bare
        } else {
            super::super::Crossing::Lean
        },
        resumes: body.resumes,
        facts,
        call_frame: (registers, calls.invalidation.clone()),
        calls: Some(calls),
        directs: Vec::new(),
    }
}

/// The facts of BaseJIT's `body`: its Stable facts, moved out of it, and the calls' direct callees.
fn base_facts(observation: &Observation<'_>, body: &mut Body, calls: &CallCode) -> OsrFacts {
    OsrFacts {
        stable: StableFacts {
            globals: std::mem::take(&mut body.stable),
            holders: std::mem::take(&mut body.holders),
            chains: std::mem::take(&mut body.chains),
            instanceofs: std::mem::take(&mut body.instanceofs),
            atoms: std::mem::take(&mut body.atoms),
            layouts: std::mem::take(&mut body.layouts),
            slots: std::mem::take(&mut body.slot_types),
            ..Default::default()
        },
        calls: LaneDependencies::of(std::iter::empty(), &calls.direct),
        ..OsrFacts::observed(observation)
    }
}

/// The lowering of a BaseJIT body, which is ready at once: its row table and its code.
fn ready_lowered(
    rows: String,
    code: Vec<u8>,
) -> quench_runtime::vm::jit_backend::OffThread<Option<LoopLowered>> {
    quench_runtime::vm::jit_backend::OffThread::ready(Some(LoopLowered {
        plan: 0,
        stable: StableFacts::default(),
        roots: Default::default(),
        clif: None,
        rows,
        code: Ok(code),
    }))
}

/// The loop's cached field reads, keyed by their field-cache site: the lane specializer's
/// field-site map, from the observation's descriptors.
fn loop_fields(
    region: &LoopRegion,
    observation: &Observation<'_>,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    let reads = region.field_reads().iter().filter_map(|(&offset, &index)| {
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
