//! The BaseJIT loop region: the facts a loop's rows read, the body the b-jit builds over them, and
//! the calls and Stable facts that body holds.

use super::super::base_region::Known;
use super::super::base_region::function::{Body, BodySpec, build_region};
use super::super::facts::immediate;
use super::super::lane_compile::LaneDependencies;
use super::super::lane_unit::InlinedCall;
use super::super::region_facts::{StableFacts, flat_table};
use super::super::tier_policy::Tiers;
use super::super::{
    Crossing, DumpSite, ElementViews, LaneHelpers, LoopRegion, NativeFieldLoad, Observation,
    dump_native_bytes, native_dump_directory,
};
use super::loop_shapes::{loop_shapes, stored_after_reads};
use super::{
    CallCode, GlobalReader, LoopLowered, OsrFacts, OsrFactsOps2, OsrOnline, PendingOsrRegion,
    RegionCalls, loop_unit,
};
use crate::ext_traits::*;
use quench_bjit::call_record::CallRecord;
use quench_runtime::bytecode::{FieldLookup, ResidualProgram};
use quench_runtime::code_dependencies::{Invalidation, PublishedCode};
use quench_runtime::vm::global_facts::{GlobalReads, GlobalTable};
use quench_runtime::vm::jit_backend::OffThread;
use quench_runtime::vm::method_cache::AtomBits;
use std::rc::Rc;

/// The facts a loop's rows read as the VM observed them: the field-site loads (`loop_fields`, then
/// `stored_after_reads`), the shapes its reads expect, and the program's constants.
pub(super) struct LoopFacts {
    rows: Vec<Option<Vec<NativeFieldLoad>>>,
    shapes: Vec<super::super::base_region::function::ShapeProto>,
    constants: Vec<quench_runtime::value::Value>,
}

impl LoopFacts {
    /// The facts of `region`'s loop, observed at its entry and read against `program`.
    pub(super) fn of(
        region: &LoopRegion,
        observation: &Observation<'_>,
        program: &ResidualProgram,
        online: Option<OsrOnline>,
    ) -> Self {
        // The field sites' loads the observation recorded, which its facts name (`OsrFacts::observed`): a shape
        // compaction retires the region, so its inline-cache rows may patch these shapes in.
        let mut rows = loop_fields(region, observation);
        stored_after_reads(region.instructions(), &mut rows);
        Self {
            rows,
            shapes: loop_shapes(region, observation),
            constants: loop_constants(program, online),
        }
    }

    /// The loads field site `site` reads.
    fn read(&self, site: u16) -> Vec<NativeFieldLoad> {
        self.rows
            .get(usize::from(site))
            .cloned()
            .flatten()
            .unwrap_or_default()
    }

    /// Whether field site `site` has loads. A field site the observation recorded a load for is filled, so
    /// its packed field rows may run direct (`function::feedback_admits`); a loop's rows need the same admission.
    fn filled(&self, site: u16) -> bool {
        matches!(self.rows.get(usize::from(site)), Some(Some(loads)) if !loads.is_empty())
    }
}

/// The constants a non-Number `LoadConst` row writes as they are (`base_region::decode::value_row`), as a
/// body's rows do: the VM's own where the compile has them, else the immediates alone. With none, every
/// `null` or `true` load in a loop was a helper step, which the stitch refuses in a loop (`interprets in
/// the loop`), so the whole region was refused.
fn loop_constants(
    program: &ResidualProgram,
    online: Option<OsrOnline>,
) -> Vec<quench_runtime::value::Value> {
    online.map(|online| online.constants).unwrap_or_else(|| {
        program
            .constants
            .iter()
            .map(|constant| immediate(constant).unwrap_or(quench_runtime::value::Value::DELETED))
            .collect()
    })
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
    flat_table(reads.chain(stores))
}

/// The loop's global reads, where the b-jit's rows hold global slots specialized (`stores` is that fact).
pub(super) fn b_jit_globals(
    region: &LoopRegion,
    program: &ResidualProgram,
    function_id: u32,
    base: bool,
    stores: Option<&AtomBits>,
    global_reads: &mut GlobalReader<'_>,
) -> Option<GlobalReads> {
    (base && region.inlining.is_none() && stores.is_some()).then(|| {
        global_reads(
            &loop_unit(program.function(function_id as usize)),
            GlobalTable::Base,
        )
    })
}

/// Runs `build` on the `Known` facts of a loop region. The field-site closures `Known` holds by reference
/// live for the call. The invalidation word is the code's, which code that folds a Stable fact and makes
/// a call reads before the rows that hold it (`Known::invalidation`).
pub(super) fn with_known<R>(
    program: &ResidualProgram,
    tiers: &'static Tiers,
    stores: Option<&AtomBits>,
    globals: Option<&GlobalReads>,
    facts: &LoopFacts,
    invalidation: usize,
    build: impl FnOnce(Known<'_>) -> R,
) -> R {
    let read = |site: u16| facts.read(site);
    let filled = |site: u16| facts.filled(site);
    let filled = stores.is_some().then_some(&filled as &dyn Fn(u16) -> bool);
    let read = stores
        .is_some()
        .then_some(&read as &dyn Fn(u16) -> Vec<NativeFieldLoad>);
    build(Known {
        program,
        stitch: &tiers.stitch,
        stores,
        reads: read,
        adds: None,
        names: None,
        invalidation: Some(invalidation),
        constants: &facts.constants,
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: filled,
        globals,
        classes: &[],
        shapes: &facts.shapes,
    })
}

/// The region BaseJIT makes of `region`'s loop over `known`, or `None` where it declines it: the only run-time
/// loop region, so a loop it declines stays interpreted (`loop_compile_in_lane` compiles it as a u-jit region).
pub(super) fn fast_pending(
    region: &LoopRegion,
    views: ElementViews,
    known: Known<'_>,
    widened: &[usize],
    observation: &Observation<'_>,
    helpers: LaneHelpers,
    (function, mut calls, invalidation): (u32, RegionCalls, Invalidation),
    base: bool,
) -> Option<Option<PendingOsrRegion>> {
    let _unit_calls = std::mem::take(&mut calls.direct);
    if !base || region.inlining.is_some() {
        return Some(None);
    }
    let registers = known.program.function(function as usize).registers;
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
    let Ok(body) = (unsafe { build_region(region, &spec, views, &calls.callees, helpers) }) else {
        return Some(None);
    };
    Some(Some(b_jit_pending(
        region,
        observation,
        body,
        calls,
        (function, registers, invalidation),
    )))
}

/// Dumps a BaseJIT body's code where native dumps are on.
fn dump_b_jit_code(header: u32, code: &[u8]) {
    if let Some(directory) = native_dump_directory() {
        dump_native_bytes(directory, DumpSite::Loop { header }, code, None, "");
    }
}

/// The calls a BaseJIT body owns: its frames and records, and the callees the region holds by identity
/// (`captured_identities`), which a collection must not free while the body lives.
fn b_jit_calls(
    region: &LoopRegion,
    calls: RegionCalls,
    frames: Vec<InlinedCall>,
    records: Vec<Box<CallRecord>>,
    registers: u16,
    invalidation: Invalidation,
) -> CallCode {
    let held = calls
        .callees
        .captured_identities(region.header as usize..=region.backedge as usize)
        .map(|(_, callee)| callee)
        .collect();
    CallCode {
        held,
        ..CallCode::of(
            (frames, calls.callees.owned, records),
            registers,
            invalidation,
        )
    }
}

/// A BaseJIT body's code as a lowering already done: BaseJIT lowers on the loop's own thread, so
/// there is no lowering to wait for.
fn ready_lowering(code: Vec<u8>) -> OffThread<Option<LoopLowered>> {
    OffThread::ready(Some(LoopLowered {
        plan: 0,
        stable: StableFacts::default(),
        roots: Default::default(),
        clif: None,
        code: Ok(code),
    }))
}

/// The region a BaseJIT body makes: its code ready to publish, with the calls and Stable facts it holds.
fn b_jit_pending(
    region: &LoopRegion,
    observation: &Observation<'_>,
    body: Body,
    calls: RegionCalls,
    (function, registers, invalidation): (u32, u16, Invalidation),
) -> PendingOsrRegion {
    dump_b_jit_code(region.header, &body.code);
    let Body {
        frames, records, ..
    } = body;
    let calls = b_jit_calls(region, calls, frames, records, registers, invalidation);
    let bare = body.bare;
    PendingOsrRegion {
        code: ready_lowering(body.code),
        watch: Rc::new(PublishedCode::new(())),
        header: region.header,
        crossing: if bare { Crossing::Bare } else { Crossing::Lean },
        resumes: body.resumes,
        facts: OsrFacts {
            stable: StableFacts {
                globals: body.stable,
                holders: body.holders,
                chains: body.chains,
                instanceofs: body.instanceofs,
                atoms: body.atoms,
                layouts: body.layouts,
                slots: body.slot_types,
                ..Default::default()
            },
            calls: LaneDependencies::of(std::iter::empty(), &calls.direct),
            ..OsrFacts::observed(observation)
        },
        call_frame: (registers, calls.invalidation.clone()),
        calls: Some(calls),
        directs: Vec::new(),
        function,
    }
}
