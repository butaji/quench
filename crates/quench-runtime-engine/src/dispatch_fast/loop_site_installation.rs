//! dispatch_fast: loop site installation.
#![allow(unused_imports)]
use super::*;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;
use quench_runtime::vm::engine_types::{HeaderRow, LoopRows};
use quench_runtime::vm::specializations::Specializations;
use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

/// The live register masks of a function, derived on the first loop site that reads them.
struct LiveRegisterMasks<'live>(std::marker::PhantomData<&'live ()>);

impl<'live> Block for LiveRegisterMasks<'live> {
    type Source = ();
    type Ready = Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>;
    type Ctx<'c> = &'c dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>> where Self: 'c;
    type Error = Infallible;

    fn materialize((): &(), live: Self::Ctx<'_>) -> Result<Self::Ready, Infallible> {
        Ok(live())
    }
}

/// The records a move pair spans: its jump is two records after the move (`install_loop_sites`).
const MOVE_PAIR_SPAN: usize = 2;
/// The links of a move pair followed by a jump, the `FUSED_CHAINS` entry (`fuse_chains`) whose head record
/// `fused_into` tests.
const MOVE_PAIR_JUMP: [u16; quench_rows::image::CHAIN_LINKS] = [
    quench_runtime::bytecode::index::MOVE,
    quench_runtime::bytecode::index::MOVE,
    quench_runtime::bytecode::index::JUMP,
    quench_rows::image::NO_OP,
];

/// Whether a record holds an own-field hint (`LaneInstruction::field_hint`) in a `field`
/// operand: every field read or store's of its receiver, and a global name access's or top-level
/// `var` capture read's of the global object (`name_row`, `lane_load_root_var`).
pub(super) fn holds_field_hint(op: Op) -> bool {
    quench_runtime::staged::stores_field(op)
        || quench_runtime::staged::reads_named_field(op)
        || quench_runtime::staged::reads_capture(op)
        || is_global_name_access(op)
}

/// Whether an instruction is a by-name load (`LOAD_NAME`) or store, whose hint a global
/// lexical declaration clears (`LaneView::clear_name_hints`).
pub(super) fn is_global_name_access(op: Op) -> bool {
    op.traits()
        .has(quench_runtime::bytecode::Traits::GLOBAL_NAME_ACCESS)
}

/// Whether an instruction's record leaves its `call_link` unread: any but a call's, whose
/// handlers keep their target hint there (`linked_script_call_entry`).
pub(super) fn holds_no_call_link(op: Op) -> bool {
    !op.traits().has(quench_runtime::bytecode::Traits::CALL_LINK)
}

/// The inputs every loop site of a function shares (`install_loop_sites`).
struct SiteContext<'a> {
    function_id: u32,
    function: &'a Function,
    decoded: &'a [WideInstruction],
    constants: &'a [Value],
    sites: &'a [quench_runtime::bytecode::FieldSite],
    records: &'a [RecordDraft],
    tiers: &'static Tiers,
    specializations: &'a std::cell::RefCell<Specializations>,
}

/// A loop site's region analysis: whether it is promotion only, the analysis failure it keeps, and the call
/// boundaries it leaves at. An admitted region is published to the memo, not kept by the site.
type SiteAnalysis = (
    bool,
    Option<quench_runtime::vm::engine_types::RegionAnalysisFailure>,
    Vec<u32>,
);

/// Gives each backward `Jump` whose loop the shared compiler admits (`analyze_osr_region`) the
/// record that counts it and enters its native code (`loop_jump_row`). Runs after every
/// other pass, which read a jump record's distance from its operand.
pub(super) fn install_loop_sites<'live>(
    function_id: u32,
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    tiers: &'static Tiers,
    specializations: &std::cell::RefCell<Specializations>,
    records: &mut [RecordDraft],
) -> Box<[LoopSite]> {
    // The masks are derived for the first loop site only: a body without a backward jump
    // needs none, and every view under a loop tier had derived them (npm scenarios under
    // --jit: axios -3.6%, playwright -2.5% instructions).
    let masks = Lazy::<LiveRegisterMasks>::default();
    let live = || *masks.get(live);
    let ctx = SiteContext {
        function_id,
        function,
        decoded,
        constants,
        sites,
        records: &*records,
        tiers,
        specializations,
    };
    let sites = collect_loop_sites(&ctx, &live);
    finish_sites(records, sites)
}

/// The loop site of each loop's furthest backward jump that the jump row and the fusion rules admit
/// (`site_record`). A nearer backward jump to the same header (a `continue`) stays a plain jump of that
/// loop: the header's region, code and memo are one (`LoopSite::region_in`, `LoopSite::code_id`), and the
/// furthest jump spans the whole loop, so a site at a nearer one would publish a region of part of it.
fn collect_loop_sites<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> Vec<(usize, LoopSite)> {
    let table_entries = branch_table_entry_records(ctx.decoded);
    let mut latched = quench_runtime::bitset::BitSet::new(ctx.decoded.len());
    let mut sites: Vec<(usize, LoopSite)> = (0..ctx.records.len())
        .rev()
        .filter_map(|pc| {
            let rows = crate::jit_routes::loop_rows_in_lane(ctx.decoded[pc].op() as usize)?;
            (closes_loop(ctx, &table_entries, pc, rows)
                && latched.insert(ctx.decoded[pc].jump_target() as usize))
            .then(|| (pc, site_record(ctx, live, pc, rows)))
        })
        .collect();
    sites.reverse();
    sites
}

/// Whether the backward jump at `pc` closes a loop: an unconditional jump where it decodes to the plain jump, a
/// conditional one (its own step first, `row_jump`'s loop arm) wherever it jumps back, and no fused record runs it.
fn closes_loop(ctx: &SiteContext<'_>, table_entries: &InstructionSet, pc: usize, rows: LoopRows) -> bool {
    let closes = ctx.decoded[pc].op().control_flow_layout().falls_through()
        || quench_runtime::staged::meaning_facts::is_jump_operation(
            crate::compiled::decoded(ctx.decoded[pc]).as_ref(),
        );
    ctx.records[pc].kind() == rows.plain.kind()
        && closes
        && !fused_into(ctx.records, ctx.decoded, table_entries, pc)
}

fn fused_into(
    records: &[RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    table_entries: &InstructionSet,
    pc: usize,
) -> bool {
    // A fused record ahead of a jump runs that jump itself, reading its offset from the jump's
    // record: a site there would replace the offset those records read with the site (the eslint
    // npm scenario under --jit jumped to a site address read as an offset). The sites are backward
    // jumps, and a move or add never fuses into a hot OSR latch (`then_fuses`), so only a move
    // chain can sit ahead of one.
    let pair = pc >= MOVE_PAIR_SPAN
        && records[pc - MOVE_PAIR_SPAN].kind().image().as_chain() == Some(MOVE_PAIR_JUMP);
    // A branch table takes its entry's jump offset the same way (`row_jump`, `Edge::Entry`):
    // babel-minify-wtb's generator `switch` under --jit jumped to a site read as an offset.
    // A chain that closes with the jump (`fuse_chains`: a Lua `for` body's store and its `CountedLoopStep`) runs it
    // as its last link, as the move pair does.
    pair || table_entries.contains(pc) || lane_frame::chain_closes_at(records, decoded, pc)
}

/// Settles the sites' hookable flags, encloses each in the admitted loops around it and places
/// each in `records` (`place_loop_site`).
fn finish_sites(records: &mut [RecordDraft], mut sites: Vec<(usize, LoopSite)>) -> Box<[LoopSite]> {
    settle_hookable(&mut sites);
    let sites: Box<[LoopSite]> = sites.into_iter().map(|(_, site)| site).collect();
    set_enclosing(&sites);
    for site in &sites {
        place_loop_site(records, site);
    }
    sites
}

/// The loop site of the backward jump at `pc` (`install_loop_sites`).
fn site_record<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    pc: usize,
    rows: LoopRows,
) -> LoopSite {
    let header = ctx.decoded[pc].jump_target();
    let analysis = analyze_site(ctx, live, header, pc);
    new_loop_site(ctx, (pc, rows), header, analysis)
}

/// The region analysis of the loop headed at `header` and closed by the backward jump at `pc`
/// (`analyze_osr_region_detailed`): its region, or where it keeps none, the failure and the call
/// boundaries it leaves at.
fn analyze_site<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    pc: usize,
) -> SiteAnalysis {
    match crate::compiled::analyze_osr_region_detailed(
        ctx.function,
        ctx.decoded,
        ctx.constants,
        ctx.sites,
        live(),
        header,
        pc as u32,
        crate::compiled::MethodCalls::Inliner,
        &|_| false,
    ) {
        Ok(region) => {
            let call_boundary_pcs = region.call_boundary_pcs();
            publish_region(ctx, header, region);
            (false, None, call_boundary_pcs)
        }
        // A call may run inlined: the site makes its region once it is hot.
        Err(failure) if failure.is_call_boundary() && live().is_some() => {
            let call_boundary_pcs = vec![failure.pc];
            (false, Some(failure), call_boundary_pcs)
        }
        // A loop the analysis rejects keeps its site, as its function's lane body may run it
        // (`loop_retire_in_lane`), and retires to the plain jump where none does.
        Err(failure) => (false, Some(failure), Vec::new()),
    }
}

/// Publishes the admitted region of the loop headed at `header` to the memo, where the loop's turns look it up
/// (`LoopSite::region_in`).
fn publish_region(ctx: &SiteContext<'_>, header: u32, region: quench_runtime::vm::engine_types::LoopRegion) {
    let key = ctx.specializations.borrow().region_key(ctx.function_id, header);
    if let Some(key) = key {
        ctx.specializations
            .borrow_mut()
            .publish_region(key, std::rc::Rc::new(region));
    }
}

/// The site of the backward jump at `pc`, closing the loop `header` heads, with its analysis.
fn new_loop_site(
    ctx: &SiteContext<'_>,
    (pc, rows): (usize, LoopRows),
    header: u32,
    analysis: SiteAnalysis,
) -> LoopSite {
    let (promotion_only, analysis_failure, call_boundary_pcs) = analysis;
    let (decoded, tiers) = (ctx.decoded, ctx.tiers);
    LoopSite {
        function: ctx.function_id,
        promotion_only,
        analysis_failure,
        call_boundary_pcs: call_boundary_pcs.into_boxed_slice(),
        header,
        backedge: pc as u32,
        jump: ctx.records[pc].jump(),
        rows,
        header_row: HeaderRow::new(LaneRow::NONE),
        hookable: holds_no_call_link(decoded[header as usize].op()),
        taken: std::cell::Cell::new(0),
        needed: std::cell::Cell::new(tiers.loops.warmup_taken),
        runs: std::cell::Cell::new(0),
        run_frame: std::cell::Cell::new(0),
        entering: std::cell::Cell::new(true),
        enclosing: std::cell::OnceCell::new(),
        declines_in_row: std::cell::Cell::new(0),
        declines: Default::default(),
        skipped_entries: std::cell::Cell::new(0),
        tiers,
        tier: std::cell::RefCell::new(quench_runtime::vm::engine_types::LoopTier::start()),
        body: std::cell::RefCell::new(LoopBody::initial(tiers)),
        body_seen: std::cell::Cell::new(0),
        body_wait: std::cell::Cell::new(quench_rows::cost::Runs::ZERO),
        body_offered: std::cell::Cell::new(false),
        enclosed: std::cell::Cell::new(true),
    }
}

/// Clears the hookable flag of each site whose header another site shares, or that lies too far
/// from its jump for the header's `call_link` (`header_site_in_lane`).
fn settle_hookable(sites: &mut [(usize, LoopSite)]) {
    let headers: Vec<u32> = sites.iter().map(|(_, site)| site.header).collect();
    for (pc, site) in sites.iter_mut() {
        // The header names its site by the distance to the site's jump (`header_site_in_lane`).
        site.hookable &= headers
            .iter()
            .filter(|header| **header == site.header)
            .count()
            == 1
            && u16::try_from(*pc - site.header as usize)
                .is_ok_and(|distance| distance < NO_CALL_LINK);
    }
}

/// Gives each site the sites that enclose it and that the region analysis admits
/// (`LoopSite::inside_admitted_loop`), so the outermost admitted loop is the one entered per run.
fn set_enclosing(sites: &[LoopSite]) {
    // The loops each site lies inside that the region analysis admits: such a loop takes the region, and the
    // site runs as plain jumps inside it (`LoopSite::inside_admitted_loop`), so the outermost admitted loop
    // is the one entered per run, not an inner loop re-entered per outer iteration.
    for (index, site) in sites.iter().enumerate() {
        let enclosing: Box<[*const LoopSite]> = sites
            .iter()
            .enumerate()
            .filter(|(other, outer)| {
                *other != index
                    && outer.header <= site.header
                    && site.backedge <= outer.backedge
                    && outer.is_admitted()
            })
            .map(|(_, outer)| std::ptr::from_ref(outer))
            .collect();
        let _ = site.enclosing.set(enclosing);
    }
}

/// Places `site` at its jump's record `jump`: the loop jump row and the site's address, and the
/// header's `call_link` where the site is hookable.
fn place_loop_site(records: &mut [RecordDraft], site: &LoopSite) {
    // An empty counted loop can step back to itself. Finish writing
    // the jump before borrowing the (possibly identical) header.
    let jump = &mut records[site.backedge as usize];
    rewrite::draft(jump, site.rows.site, Why::INSTALL.rule());
    jump.set_loop_site(site);
    hook_header(&records[site.header as usize], site);
}

/// The header's `call_link` names the jump where `site` is hookable.
fn hook_header(header: &LaneInstruction, site: &LoopSite) {
    if site.hookable {
        header.call_link.set((site.backedge - site.header) as u16);
    }
}
