//! dispatch_fast: loop site installation.
#![allow(unused_imports)]
use super::*;
use quench_runtime::bitset::BitSet;

/// The records a move pair spans: its jump is two records after the move (`install_loop_sites`).
const MOVE_PAIR_SPAN: usize = 2;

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

/// The handler of a loop site's backward jump: the jump row in the loop's flag (`FLAG_LOOP`), which
/// takes the jump while the site warms up and leaves any other to `loop_jump_miss`.
pub(super) fn loop_jump_row() -> Handler {
    row_jump!(
        JUMP,
        true,
        FLAG_LOOP,
        { quench_runtime::staged::NO_LINK },
        { quench_runtime::staged::NO_LINK },
        { quench_runtime::staged::NO_LINK }
    ) as Handler
}

/// The inputs every loop site of a function shares (`install_loop_sites`).
struct SiteContext<'a> {
    function_id: u32,
    function: &'a Function,
    decoded: &'a [WideInstruction],
    constants: &'a [Value],
    sites: &'a [quench_runtime::bytecode::FieldSite],
    records: &'a [LaneInstruction],
    diagnostics: bool,
    tiers: &'static Tiers,
}

/// A loop site's region analysis: its region, whether it is promotion only, the analysis failure
/// it keeps, and the call boundaries it leaves at.
type SiteAnalysis = (
    std::cell::OnceCell<quench_runtime::vm::engine_types::LoopRegion>,
    bool,
    Option<quench_runtime::vm::engine_types::RegionAnalysisFailure>,
    Vec<u32>,
);

/// Gives each backward `Jump` whose loop the shared compiler admits (`analyze_osr_region`) the
/// record that counts it and enters its native code (`loop_jump_row`). Runs after every
/// other pass, which read a jump record's distance from its operand.
// HAND-WRITTEN [Operation Jump]
// Why: matches Jump rows by hand to decide which backward jumps become loop sites and installs them itself.
// Delete by: a loop entry edge fact minted at publish, plus a staged Jump row query, should pick the sites instead.
pub(super) fn install_loop_sites<'live>(
    function_id: u32,
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    (diagnostics, tiers): (bool, &'static Tiers),
    records: &mut [LaneInstruction],
) -> (
    Box<[LoopSite]>,
    Vec<(crate::compiled::RegionRejection, usize)>,
) {
    // The masks are derived for the first loop site only: a body without a backward jump
    // needs none, and every view under a loop tier had derived them (npm scenarios under
    // --jit: axios -3.6%, playwright -2.5% instructions).
    let masks = std::cell::OnceCell::new();
    let live = || *masks.get_or_init(live);
    let ctx = SiteContext {
        function_id,
        function,
        decoded,
        constants,
        sites,
        records: &*records,
        diagnostics,
        tiers,
    };
    let (sites, rejections) = collect_loop_sites(&ctx, &live);
    let parked = parked_sites(&ctx, &sites, &live);
    let sites = finish_sites(records, sites, &parked);
    (sites, rejections)
}

/// The loop site of each backward jump that the jump row and the fusion rules admit (`site_record`),
/// with the rejections the region analysis counts where diagnostics run.
fn collect_loop_sites<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> (
    Vec<(usize, LoopSite)>,
    Vec<(crate::compiled::RegionRejection, usize)>,
) {
    let backward = jump_row::<JUMP>(true) as *const ();
    let table_entries = branch_table_entry_records(ctx.decoded);
    let mut rejections = Vec::new();
    let sites: Vec<(usize, LoopSite)> = (0..ctx.records.len())
        .filter(|pc| {
            ctx.records[*pc].handler == backward
                && quench_runtime::staged::meaning_facts::is_jump_operation(
                    quench_runtime::staged::Operation::<(), ()>::decode(
                        ctx.decoded[*pc],
                        quench_runtime::staged::DecodeContext::EMPTY,
                    )
                    .as_ref(),
                )
                && !fused_into(ctx.records, &table_entries, *pc)
        })
        .map(|pc| (pc, site_record(ctx, live, pc, &mut rejections)))
        .collect();
    (sites, rejections)
}

/// Which of `sites` are parked. The tiers run a loop the interpreter's kernel takes slower than the
/// kernel does (`Recurrence::beats_rows`): in every mode that loop's site is parked, its jump a plain
/// jump, so its kernel runs it (`install_loop_kernels`). The kernel places the site where it stands
/// down (`LoopKernel::stand_down`), and the tiers take the loop from there.
fn parked_sites<'live>(
    ctx: &SiteContext<'_>,
    sites: &[(usize, LoopSite)],
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> BitSet {
    BitSet::from_fn(sites.len(), |index| {
        let (pc, site) = &sites[index];
        loop_kernel::LoopKernel::beats_rows(
            ctx.decoded,
            ctx.constants,
            ctx.function,
            (site.header as usize, *pc),
            live().map(|masks| &**masks),
        )
    })
}

fn fused_into(records: &[LaneInstruction], table_entries: &InstructionSet, pc: usize) -> bool {
    // A fused record ahead of a jump runs that jump itself, reading its offset from the jump's
    // record: a site there would replace the offset those records read with the site (the eslint
    // npm scenario under --jit jumped to a site address read as an offset). The sites are backward
    // jumps, and a move or add never fuses into a hot OSR latch (`then_fuses`), so only a move
    // chain can sit ahead of one.
    let pair = pc >= MOVE_PAIR_SPAN
        && records[pc - MOVE_PAIR_SPAN].handler == move_pair_jump_handler() as *const ();
    // A branch table takes its entry's jump offset the same way (`row_jump`, `Edge::Entry`):
    // babel-minify-wtb's generator `switch` under --jit jumped to a site read as an offset.
    pair || table_entries.contains(pc)
}

/// Settles the sites' hookable flags, encloses each in the admitted loops around it and places
/// each in `records` (`place_loop_site`), those `parked` parked (`park_loop_site`).
fn finish_sites(
    records: &mut [LaneInstruction],
    mut sites: Vec<(usize, LoopSite)>,
    parked: &BitSet,
) -> Box<[LoopSite]> {
    settle_hookable(&mut sites);
    let sites: Box<[LoopSite]> = sites.into_iter().map(|(_, site)| site).collect();
    set_enclosing(&sites);
    for (index, site) in sites.iter().enumerate() {
        let (head, tail) = records.split_at_mut(site.backedge as usize);
        if parked.contains(index) {
            park_loop_site(&mut tail[0], site);
        } else {
            place_loop_site(&mut tail[0], &head[site.header as usize], site);
        }
    }
    sites
}

/// The loop site of the backward jump at `pc` (`install_loop_sites`), counting its rejection in
/// `rejections` where diagnostics run.
fn site_record<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    pc: usize,
    rejections: &mut Vec<(crate::compiled::RegionRejection, usize)>,
) -> LoopSite {
    let header = ctx.decoded[pc].jump_target();
    let analysis = analyze_site(ctx, live, header, pc, rejections);
    new_loop_site(ctx, pc, header, analysis)
}

/// The region analysis of the loop headed at `header` and closed by the backward jump at `pc`
/// (`analyze_osr_region_detailed`): its region, or where it keeps none, the failure and the call
/// boundaries it leaves at.
fn analyze_site<'live>(
    ctx: &SiteContext<'_>,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    pc: usize,
    rejections: &mut Vec<(crate::compiled::RegionRejection, usize)>,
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
            (
                std::cell::OnceCell::from(region),
                false,
                None,
                call_boundary_pcs,
            )
        }
        // A call may run inlined: the site makes its region once it is hot.
        Err(failure) if failure.is_call_boundary() && live().is_some() => (
            std::cell::OnceCell::new(),
            false,
            Some(failure),
            vec![failure.pc],
        ),
        Err(failure) => rejected_site(ctx, rejections, failure),
    }
}

/// The analysis of a loop the region analysis rejects: it keeps its site, diagnostics or not, as
/// its function's lane body may run it (`loop_retire_in_lane`), and the site retires to the plain
/// jump where none does. A diagnostics run counts the rejection and tiers as any other.
fn rejected_site(
    ctx: &SiteContext<'_>,
    rejections: &mut Vec<(crate::compiled::RegionRejection, usize)>,
    failure: quench_runtime::vm::engine_types::RegionAnalysisFailure,
) -> SiteAnalysis {
    let reason = failure.reason;
    if ctx.diagnostics {
        count_rejection(rejections, reason);
    }
    (std::cell::OnceCell::new(), false, Some(failure), Vec::new())
}

/// Counts one more rejection of `reason` among the diagnostics' rejections.
fn count_rejection(
    rejections: &mut Vec<(crate::compiled::RegionRejection, usize)>,
    reason: crate::compiled::RegionRejection,
) {
    if let Some((_, count)) = rejections
        .iter_mut()
        .find(|(existing, _)| *existing == reason)
    {
        *count += 1;
    } else {
        rejections.push((reason, 1));
    }
}

/// The site of the backward jump at `pc`, closing the loop `header` heads, with its analysis.
fn new_loop_site(
    ctx: &SiteContext<'_>,
    pc: usize,
    header: u32,
    analysis: SiteAnalysis,
) -> LoopSite {
    let (region, promotion_only, analysis_failure, call_boundary_pcs) = analysis;
    let (decoded, diagnostics, tiers) = (ctx.decoded, ctx.diagnostics, ctx.tiers);
    LoopSite {
        function: ctx.function_id,
        promotion_only,
        analysis_failure,
        call_boundary_pcs: call_boundary_pcs.into_boxed_slice(),
        region,
        inline_region: std::cell::OnceCell::new(),
        header,
        backedge: pc as u32,
        jump: ctx.records[pc].jump(),
        header_handler: std::cell::Cell::new(std::ptr::null()),
        hookable: holds_no_call_link(decoded[header as usize].op()),
        taken: std::cell::Cell::new(0),
        needed: std::cell::Cell::new(tiers.loops.warmup_taken),
        entering: std::cell::Cell::new(true),
        enclosing: std::cell::OnceCell::new(),
        declines_in_row: std::cell::Cell::new(0),
        declines: Default::default(),
        skipped_entries: std::cell::Cell::new(0),
        diagnostics,
        tiers,
        lane_backedge_count: std::cell::Cell::new(0),
        native_entry_attempts: std::cell::Cell::new(0),
        native_region_runs: std::cell::Cell::new(0),
        tier_ups: std::cell::Cell::new(0),
        body_runs: std::cell::Cell::new(0),
        entry_guard_misses: std::cell::Cell::new(0),
        native_exits: std::cell::Cell::new(0),
        widenings: std::cell::Cell::new(0),
        compile_attempts: std::cell::Cell::new(0),
        compile_successes: std::cell::Cell::new(0),
        tier: std::cell::RefCell::default(),
        body: std::cell::RefCell::new(LoopBody::initial(tiers)),
        body_seen: std::cell::Cell::new(0),
        body_wait: std::cell::Cell::new(0),
        body_offered: std::cell::Cell::new(false),
        refused_epoch: std::cell::Cell::new(loop_runs::NO_REFUSAL),
        refused_view: std::cell::Cell::new(std::ptr::null()),
        refused_wait: std::cell::Cell::new(0),
        refused_span: std::cell::Cell::new(0),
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
fn place_loop_site(jump: &mut LaneInstruction, header: &LaneInstruction, site: &LoopSite) {
    jump.handler = loop_jump_row() as *const ();
    let placed = jump.set_loop_site(site);
    debug_assert!(placed, "the site's address fits 48 bits");
    hook_header(header, site);
}

/// The header's `call_link` names the jump where `site` is hookable.
fn hook_header(header: &LaneInstruction, site: &LoopSite) {
    if site.hookable {
        header.call_link.set((site.backedge - site.header) as u16);
    }
}

/// `LoopSite::needed` of a parked site: its warm-up never ends, so its jump row takes the jump.
const PARKED: u32 = u32::MAX;

/// Parks `site` at its jump's record `jump` (`install_loop_sites`): the loop jump row and the site's
/// address, as a placed site's, so no fusion runs the jump from another record, but a warm-up that
/// never ends, and the header's `call_link` left to the loop's kernel (`install_loop_kernels`). The
/// jump row takes the jump until the site is unparked (`unpark_loop_site`).
fn park_loop_site(jump: &mut LaneInstruction, site: &LoopSite) {
    jump.handler = loop_jump_row() as *const ();
    let placed = jump.set_loop_site(site);
    debug_assert!(placed, "the site's address fits 48 bits");
    site.needed.set(PARKED);
}

/// Unparks `site`, whose loop's header record is `header`: its warm-up starts now, and the header
/// names its jump where it is hookable. The tiers take the loop from here on.
pub(super) fn unpark_loop_site(header: &LaneInstruction, site: &LoopSite) {
    site.taken.set(0);
    site.needed.set(site.tiers.loops.warmup_taken);
    hook_header(header, site);
}

/// Whether `site` is parked (`park_loop_site`): its loop's kernel runs it, and its jump takes the jump
/// until the kernel stands down (`LoopKernel::stand_down`) or no kernel takes the loop.
pub(super) fn site_parked(site: &LoopSite) -> bool {
    site.needed.get() == PARKED
}
