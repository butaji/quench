//! The placement of a body's proved rows: the layout the linker reads (`Layout`), the rows planned and linked behind it
//! (`place_rows`), and the body they make (`body_of`).

use super::*;
#[path = "local_views.rs"]
mod local_views;
use super::super::link::entry::entry_facts;
use super::super::link::{Linked, link};
use quench_facts::call_facts::ReturnFact;
use quench_runtime::vm::pinned::Pinned;

/// The proved rows a body places: the decoded rows with their kinds and reprs, the rows its span reaches, and the
/// scratch register the rows write past the function's own.
struct Rows {
    frames: Vec<InlinedCall>,
    /// The feedback owners of the inlined callees' sites, which the body subscribes to (`Body::sites`).
    inlined_sites: Box<[u32]>,
    facts: Vec<GlobalFact>,
    decoded: Vec<Decoded>,
    kinds: Vec<Option<OperandKinds>>,
    reprs: Reprs,
    reached: BitSet,
    scratch: usize,
    /// What the body's completing rows prove of its return value (`proofs::prove`).
    returns: ReturnFact,
}

/// What a body's layout takes from its proofs and sites, owned, so that the layout borrows the rest.
struct Inputs<'a> {
    homes: Homes,
    webs: Webs,
    stores: bool,
    facts: EntryFacts,
    prototypes: Vec<ClassProto>,
    shapes: Vec<ShapeProto>,
    guards: Vec<crate::compiled::base_region::declared::EntryGuard>,
    proven_args: super::super::call_args::ProvenArgs<'a>,
    identities: Vec<(u16, u64)>,
    builtins: Vec<Option<super::super::call_plan::builtin::BuiltinCall>>,
    chain_holders: std::cell::RefCell<Vec<u32>>,
}

/// A body's rows planned and linked, with what the body reports of them.
struct Placed {
    linked: Linked,
    generic: Box<[u32]>,
    exits: usize,
    covered: usize,
    records: Vec<Pinned<CallRecord>>,
}

/// The body of a stitched region or function: its rows proved and placed, and the body they make.
pub(super) fn assemble<P>(
    region: &LoopRegion, spec: &BodySpec, mut sites: Sites, helpers: LaneHelpers,
    admit: impl FnOnce(EntryWork) -> Result<P, Refusal>,
) -> Result<(Body, P), Refusal> {
    let (stitched, mut rows, mut inputs) = prepare(region, spec, &mut sites, helpers)?;
    let local_views = if sites.views == Views::Frame {
        Box::default()
    } else {
        local_views::plan(sites.ending, &stitched.origins, &mut rows, &mut inputs.facts.relies)
    };
    let layout = Layout {
        id: spec.function,
        span: Span::of(region, rows.decoded.len(), &stitched.live),
        homes: inputs.homes,
        webs: inputs.webs,
        ending: sites.ending,
        callees: sites.targets,
        origins: &stitched.origins,
        copies: &stitched.copies,
        entries: &stitched.entries,
        realm: inputs.facts.realm,
        relies: &inputs.facts.relies,
        number_held: &inputs.facts.number_held,
        entry_reads: &inputs.facts.entry_reads,
        proven_args: &inputs.proven_args,
        numbers: inputs.facts.numbers,
        prototypes: inputs.prototypes,
        shapes: inputs.shapes,
        guards: inputs.guards,
        arguments: spec.key,
        stores: inputs.stores,
        identities: inputs.identities,
        reads: sites.known.reads,
        holders: &inputs.chain_holders,
        builtins: &inputs.builtins,
        keyed: &sites.callees.keyed,
        key: super::super::link::entry::key_facts(sites.function, &spec.key),
        observed_args: spec.observed_args,
        param_registers: spec.param_registers,
    };
    let (exits, loops, covered) = row_counts(&layout, &rows.decoded, &rows.reached);
    let proof = admit(EntryWork {
        loop_work: loop_work(spec, &layout, &rows, loops),
        calls: !sites.callees.owned.is_empty(),
        length: covered,
    })?;
    let placed = place_rows(&layout, &rows, helpers, exits, covered)?;
    Ok((body_of(&layout, placed, rows, &sites, spec, local_views), proof))
}

/// Count only probes still needed by reachable rows. A folded read or a receiver
/// already proved at the row does not pay for a general cache lookup.
fn loop_work(spec: &BodySpec, layout: &Layout, rows: &Rows, loops: bool) -> LoopWork {
    let Some(sites) = spec.loops.filter(|_| loops) else {
        return LoopWork::of_code(loops);
    };
    let mut bytecodes = 0u64;
    let mut probes = 0u64;
    for site in sites {
        let trips = site.body_trips();
        bytecodes = bytecodes.saturating_add(trips.scaled(site.span()).get());
        // Folding can remove rows and inlining can add them. The loop bounds
        // name caller PCs, whereas reachability and proofs name stitched rows.
        let start = |pc| {
            let at = layout.entries.partition_point(|&(entry, _)| entry < pc);
            layout.entries.get(at).map_or(rows.decoded.len(), |&(_, row)| row as usize)
        };
        let reads = (start(site.header)..start(site.backedge.saturating_add(1)))
            .filter(|&index| {
                let row = &rows.decoded[index];
                rows.reached.contains(index) && row.heap == Some(Heap::Site) && !row.proven && !leaves(layout, row)
            })
            .count();
        probes = probes.saturating_add(trips.scaled(reads as u64).get());
    }
    LoopWork::Measured { bytecodes, probes }
}

/// The body's stitched program, its rows proved over their span, and the inputs its layout takes.
fn prepare<'a, 'b: 'a>(
    region: &LoopRegion, spec: &BodySpec<'a>, sites: &mut Sites<'b>, helpers: LaneHelpers,
) -> Result<(Stitched, Rows, Inputs<'a>), Refusal> {
    let mut stitched = stitch_sites(region, spec, sites, helpers);
    let scratch = scratch(&stitched.rows, spec.registers);
    let span = Span::of(region, stitched.rows.len(), &stitched.live);
    let (rows, reached) = reached_rows(&mut stitched.rows, &span, sites.ending, helpers)?;
    let (prototypes, shapes, guards) =
        (sites.known.classes.to_vec(), sites.known.shapes.to_vec(), sites.known.guards.to_vec());
    let proofs = proofs_of(region, spec, sites, &stitched, &span, &reached);
    let proof = analyse(&proofs, rows, (&prototypes, &shapes, &guards), helpers)?;
    let proven_args = argument_proofs(sites, spec, &proof, &span);
    let (rows, inputs) = rows_and_inputs(
        region,
        sites,
        &mut stitched,
        (proof, reached, scratch),
        (proven_args, prototypes, shapes, guards),
    );
    Ok((stitched, rows, inputs))
}

/// The rows a body places and the inputs its layout takes, from the proofs of its stitched rows.
fn rows_and_inputs<'a>(
    region: &LoopRegion,
    sites: &Sites,
    stitched: &mut Stitched,
    (proof, reached, scratch): (Analysed, BitSet, usize),
    (proven_args, prototypes, shapes, guards): (
        super::super::call_args::ProvenArgs<'a>,
        Vec<ClassProto>,
        Vec<ShapeProto>,
        Vec<crate::compiled::base_region::declared::EntryGuard>,
    ),
) -> (Rows, Inputs<'a>) {
    let rows = Rows {
        frames: std::mem::take(&mut stitched.frames),
        inlined_sites: callee_sites(stitched),
        facts: std::mem::take(&mut stitched.facts),
        decoded: proof.decoded,
        kinds: proof.kinds,
        reprs: proof.reprs,
        reached,
        scratch,
        returns: proof.returns,
    };
    let inputs = Inputs {
        homes: proof.homes,
        webs: proof.webs,
        stores: proof.stores,
        facts: proof.facts,
        prototypes,
        shapes,
        guards,
        proven_args,
        identities: captured_identities(sites, region),
        builtins: sites.callees.builtins(),
        chain_holders: std::cell::RefCell::new(Vec::new()),
    };
    (rows, inputs)
}

/// The feedback owners of the inlined callees' sites, which the body subscribes to (`Body::sites`).
fn callee_sites(stitched: &Stitched) -> Box<[u32]> {
    distinct(
        stitched
            .feedback
            .iter()
            .flat_map(|feedback| feedback.sites.iter().copied()),
    )
}

/// The stitched program of the body's parts.
fn stitch_sites(
    region: &LoopRegion,
    spec: &BodySpec,
    sites: &mut Sites,
    helpers: LaneHelpers,
) -> Stitched {
    super::super::stitch::stitch(
        region,
        parts(region, sites, helpers),
        spec.registers,
        sites.ending,
    )
}

/// The proof context of the body's rows over the span and the rows it reaches.
fn proofs_of<'a>(
    region: &'a LoopRegion,
    spec: &'a BodySpec<'a>,
    sites: &Sites<'a>,
    stitched: &'a Stitched,
    span: &'a Span<'a>,
    reached: &'a BitSet,
) -> Proofs<'a> {
    Proofs {
        region,
        spec,
        function: sites.function,
        ending: sites.ending,
        stitched,
        span,
        reached,
    }
}

/// The argument proofs of the body's direct calls (`ProvenArgs`), seeded by its declared Numbers and the pinned double webs
/// its entry guards hold, and its pinned int32 webs.
fn argument_proofs<'a>(
    sites: &Sites<'a>,
    spec: &BodySpec<'a>,
    proof: &Analysed,
    span: &Span,
) -> super::super::call_args::ProvenArgs<'a> {
    // The entry guards hold the pinned int32 and double webs live at the header (`entry_rows`, which every entry runs), so
    // the argument proof starts from them as well as from the declared Numbers.
    let (pinned_ints, pinned_doubles) =
        super::super::call_args::entry_pins(&proof.homes, &proof.webs, span);
    let seeded: Vec<Register> = proof
        .facts
        .numbers
        .iter()
        .copied()
        .chain(pinned_doubles)
        .collect();
    super::super::call_args::ProvenArgs::new(
        sites.function,
        &spec.known.program.constants,
        seeded,
        pinned_ints,
    )
}

/// Plans the body's rows (`plan_row`, `tile`), then links them.
fn place_rows(
    layout: &Layout,
    rows: &Rows,
    helpers: LaneHelpers,
    exits: usize,
    covered: usize,
) -> Result<Placed, Refusal> {
    let mut planned = plan_rows(layout, rows, helpers)?;
    let decoded = &rows.decoded[..];
    let labels = row_labels(decoded);
    let linked = link(layout, &planned, &labels)?;
    let size = linked.code.len();
    residuals::report_rows(layout, layout.span.region.header, decoded, &planned, size);
    let records = planned
        .iter_mut()
        .flat_map(|row| std::mem::take(&mut row.owned));
    let generic = generic_records(layout, decoded, &rows.reached);
    Ok(Placed {
        linked,
        generic,
        exits,
        covered,
        records: records.collect(),
    })
}

/// The rows planned, each on its own or as a tile (`plan_singles`, `tile`).
fn plan_rows(
    layout: &Layout,
    rows: &Rows,
    helpers: LaneHelpers,
) -> Result<Vec<Planned>, Refusal> {
    let decoded = &rows.decoded[..];
    let singles = plan_singles(
        layout,
        (decoded, &rows.reprs, &rows.kinds[..]),
        &rows.reached,
        helpers,
    )?;
    let mut planned = tile::tiled(layout, decoded, singles);
    // An image body names the process statics its rows take by symbol: their addresses are this process's.
    if helpers == LaneHelpers::Ahead {
        planned.iter_mut().try_for_each(name_process_statics)?;
    }
    Ok(planned)
}

/// The label each decoded row carries in a dumped body's row table (`link::row_map`) and in the exits
/// census by row kind (`checks_certificate::b_jit_exit_kinds`); none unless dumping or tracing `jones`.
fn row_labels(decoded: &[Decoded]) -> Vec<String> {
    if super::super::super::diagnostics::native_dump_directory().is_some()
        || quench_runtime::trace::Trace::Jones.on()
    {
        decoded
            .iter()
            .map(|row| format!("{:?} {:?} {:?}", row.kind, row.heap, row.step))
            .collect()
    } else {
        Vec::new()
    }
}

/// The Stable facts a body holds: those its rows fold, the globals its region holds, and its callees' held facts.
fn stable_of(
    facts: Vec<GlobalFact>,
    spec: &BodySpec,
    region: &LoopRegion,
    callees: &Callees,
) -> Box<[GlobalFact]> {
    distinct(
        facts
            .into_iter()
            .chain(held_stores(spec.known, region))
            .chain(callees.held_facts()),
    )
}

/// The body the placed rows make: its code and tables, and what its rows fold and hold (`Body`).
fn body_of(layout: &Layout, placed: Placed, rows: Rows, sites: &Sites, spec: &BodySpec, local_views: Box<[u16]>) -> Body {
    Body {
        local_views,
        code: placed.linked.code,
        rows: placed.linked.rows,
        covered: placed.covered,
        exits: placed.exits,
        records: placed.records,
        frames: rows.frames,
        stable: stable_of(rows.facts, spec, layout.span.region, sites.callees),
        holders: body_holders(layout, &rows.decoded),
        chains: held_chains(&rows.decoded),
        instanceofs: held_instanceofs(&rows.decoded),
        constructors: held_constructors(&rows.decoded),
        bare: bare_run(layout, layout.span.region, &rows.decoded),
        layouts: held_layouts(&rows.decoded),
        slot_types: held_slot_types(&rows.decoded),
        shapes: held_object_shapes(&rows.decoded),
        resumes: placed.linked.resumes, scratch: rows.scratch,
        named_shapes: named_shapes(&rows.decoded),
        number_guards: placed.linked.number_guards,
        proven_entry: placed.linked.proven_entry,
        certificate: placed.linked.certificate,
        uses_this: quench_runtime::bytecode::activation_reads_this(spec.known.program, sites.function),
        symbols: placed.linked.symbols.into(), entries: placed.linked.entries.into(),
        generic: placed.generic,
        sites: rows.inlined_sites,
        integrity: held_integrity(&rows.decoded),
        returns: rows.returns,
        leaves: leave_facts(layout, &rows.decoded, &rows.reached),
        entry: entry_facts(layout),
        arguments: Box::new([]),
    }
}

/// The frame facts each reached row of the body's own function that leaves holds before it, by PC, ascending
/// (`Body::leaves`).
fn leave_facts(
    layout: &Layout,
    decoded: &[Decoded],
    reached: &BitSet,
) -> Box<[(u32, quench_runtime::vm::engine_types::FrameFacts)]> {
    decoded
        .iter()
        .enumerate()
        .filter(|(k, row)| reached.contains(*k) && leaves(layout, row) && !layout.inlined(*k as u32))
        .map(|(k, row)| (k as u32, row.leave.clone().unwrap_or_default()))
        .collect()
}

/// Each row planned on its own, in order, over its reached flag and its reprs and kinds.
pub(super) fn plan_singles(
    layout: &Layout,
    (decoded, reprs, kinds): (&[Decoded], &Reprs, &[Option<OperandKinds>]),
    reached: &BitSet,
    helpers: LaneHelpers,
) -> Result<Vec<Planned>, Refusal> {
    decoded
        .iter()
        .enumerate()
        .map(|(k, row)| {
            plan_row(
                layout,
                (reprs, kinds[k].as_ref()),
                decoded,
                reached.contains(k),
                k as u32,
                row,
                helpers,
            )
        })
        .collect::<Result<Vec<_>, _>>()
}

/// The body's counts: its reached rows that leave, whether it loops, and its reached rows that do not.
pub(super) fn row_counts(
    layout: &Layout,
    decoded: &[Decoded],
    reached: &BitSet,
) -> (usize, bool, usize) {
    let exits = decoded
        .iter()
        .enumerate()
        .filter(|(k, row)| reached.contains(*k) && leaves(layout, row))
        .count();
    let loops = decoded
        .iter()
        .enumerate()
        .any(|(k, row)| row.target.is_some_and(|target| target <= k as u32));
    (exits, loops, reached.iter().count() - exits)
}

/// Whether the body is bare: it binds no window header (`stencil_run::run_bare`), so a body that reads the captures word
/// (`CONTEXT_BODY`: a capture read of any row, or an entry identity test of a captured callee) is no bare one.
pub(super) fn bare_run(layout: &Layout, region: &LoopRegion, decoded: &[Decoded]) -> bool {
    let reads_captures = !layout.identities.is_empty()
        || !region.captures.is_empty()
        || !region.stored_captures.is_empty();
    layout.realm.is_none()
        && !reads_captures
        && decoded.iter().all(|row| {
            row.heap.is_none() && !row.makes_calls() && !row.step.is_some_and(Step::reads_payload)
        })
}
