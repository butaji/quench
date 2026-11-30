//! dispatch_fast: loop site installation.
#![allow(unused_imports)]
use super::*;

/// The records a move pair spans: its jump is two records after the move (`install_loop_sites`).
const MOVE_PAIR_SPAN: usize = 2;

/// Whether a record holds an own-field hint (`LaneInstruction::field_hint`) in a `field`
/// operand: every field read or store's of its receiver, and a global name access's or top-level
/// `var` capture read's of the global object (`name_row`, `lane_load_root_var`).
pub(super) fn holds_field_hint(op: Op) -> bool {
    quench_runtime::staged::stores_field(op) || quench_runtime::staged::reads_named_field(op) || quench_runtime::staged::reads_capture(op) || is_global_name_access(op)
}

/// Whether an instruction is a by-name load (`LOAD_NAME`) or store, whose hint a global
/// lexical declaration clears (`LaneView::clear_name_hints`).
pub(super) fn is_global_name_access(op: Op) -> bool {
    op.traits().has(quench_runtime::bytecode::Traits::GLOBAL_NAME_ACCESS)
}

/// Whether an instruction's record leaves its `call_link` unread: any but a call's, whose
/// handlers keep their target hint there (`linked_script_call_entry`).
pub(super) fn holds_no_call_link(op: Op) -> bool {
    !op.traits().has(quench_runtime::bytecode::Traits::CALL_LINK)
}

/// The handler of a loop site's backward jump: the jump row in the loop's flag (`FLAG_LOOP`), which
/// takes the jump while the site warms up and leaves any other to `loop_jump_miss`.
pub(super) fn loop_jump_row() -> Handler {
    row_jump!(JUMP, true, FLAG_LOOP, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler
}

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
    (diagnostics, tiers): (bool, &'static Tiers),
    records: &mut [LaneInstruction],
) -> (Box<[LoopSite]>, Vec<(crate::compiled::RegionRejection, usize)>) {
    let backward = jump_row::<JUMP>(true) as *const ();
    let table_entries = branch_table_entry_records(decoded);
    // A fused record ahead of a jump runs that jump itself, reading its offset from the jump's
    // record: a site there would replace the offset those records read with the site (the eslint
    // npm scenario under --jit jumped to a site address read as an offset). The sites are backward
    // jumps, and a move or add never fuses into a hot OSR latch (`then_fuses`), so only a move
    // chain can sit ahead of one.
    let fused_into = |pc: usize| {
        let pair = pc >= MOVE_PAIR_SPAN
            && records[pc - MOVE_PAIR_SPAN].handler == move_pair_jump_handler() as *const ();
        // A branch table takes its entry's jump offset the same way (`row_jump`, `Edge::Entry`):
        // babel-minify-wtb's generator `switch` under --jit jumped to a site read as an offset.
        pair || table_entries.contains(pc)
    };
    // The masks are derived for the first loop site only: a body without a backward jump
    // needs none, and every view under a loop tier had derived them (npm scenarios under
    // --jit: axios -3.6%, playwright -2.5% instructions).
    let masks = std::cell::OnceCell::new();
    let live = || *masks.get_or_init(live);
    let mut rejections = Vec::new();
    let sites: Vec<(usize, LoopSite)> = (0..records.len())
        .filter(|pc| records[*pc].handler == backward && matches!(quench_runtime::staged::Operation::<(), ()>::decode(decoded[*pc], quench_runtime::staged::DecodeContext::EMPTY), Some(quench_runtime::staged::Operation::Jump)) && !fused_into(*pc))
        .map(|pc| {
            let header = decoded[pc].jump_target();
            let (region, promotion_only, analysis_failure, call_boundary_pcs) = match crate::compiled::analyze_osr_region_detailed(
                function,
                decoded,
                constants,
                sites,
                live(),
                header,
                pc as u32, crate::compiled::MethodCalls::Inliner, &|_| false,
            ) {
                Ok(region) => {
                    let call_boundary_pcs = region.call_boundary_pcs();
                    (std::cell::OnceCell::from(region), false, None, call_boundary_pcs)
                }
                // A call may run inlined: the site makes its region once it is hot.
                Err(failure)
                    if failure.is_call_boundary() && live().is_some() =>
                {
                    (
                        std::cell::OnceCell::new(),
                        false,
                        Some(failure),
                        vec![failure.pc],
                    )
                }
                Err(failure) => {
                    let reason = failure.reason;
                    if diagnostics {
                        if let Some((_, count)) =
                            rejections.iter_mut().find(|(existing, _)| *existing == reason)
                        {
                            *count += 1;
                        } else {
                            rejections.push((reason, 1));
                        }
                    }
                    // A loop the region analysis rejects keeps its site, diagnostics or not: its
                    // function's lane body may run it (`loop_retire_in_lane`), and the
                    // site retires to the plain jump where none does. A diagnostics run tiers
                    // as any other.
                    (std::cell::OnceCell::new(), false, Some(failure), Vec::new())
                }
            };
            (
                pc,
                LoopSite {
                    function: function_id,
                    promotion_only,
                    analysis_failure,
                    call_boundary_pcs: call_boundary_pcs.into_boxed_slice(),
                    region,
                    inline_region: std::cell::OnceCell::new(),
                    header,
                    backedge: pc as u32,
                    jump: records[pc].jump(),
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
                    tier: std::cell::RefCell::default(), body: std::cell::RefCell::new(LoopBody::initial(tiers)), body_seen: std::cell::Cell::new(0), body_wait: std::cell::Cell::new(0), body_offered: std::cell::Cell::new(false),
                    refused_epoch: std::cell::Cell::new(loop_runs::NO_REFUSAL), refused_view: std::cell::Cell::new(std::ptr::null()), refused_wait: std::cell::Cell::new(0), refused_span: std::cell::Cell::new(0), enclosed: std::cell::Cell::new(true),
                },
            )
        })
        .collect();
    let mut sites = sites;
    // The tiers run a loop the interpreter's kernel takes slower than the kernel does (`Recurrence::beats_rows`): in
    // every mode that loop keeps no site, so its kernel runs it (`install_loop_kernels`).
    sites.retain(|(pc, site)| !loop_kernel::LoopKernel::beats_rows(decoded, constants, function, (site.header as usize, *pc), live().map(|masks| &**masks)));
    let headers: Vec<u32> = sites.iter().map(|(_, site)| site.header).collect();
    for (pc, site) in &mut sites {
        // The header names its site by the distance to the site's jump (`header_site_in_lane`).
        site.hookable &= headers.iter().filter(|header| **header == site.header).count() == 1
            && u16::try_from(*pc - site.header as usize).is_ok_and(|distance| distance < NO_CALL_LINK);
    }
    let pcs: Vec<usize> = sites.iter().map(|(pc, _)| *pc).collect();
    let sites: Box<[LoopSite]> = sites.into_iter().map(|(_, site)| site).collect();
    // The loops each site lies inside that the region analysis admits: such a loop takes the region, and the
    // site runs as plain jumps inside it (`LoopSite::inside_admitted_loop`), so the outermost admitted loop
    // is the one entered per run, not an inner loop re-entered per outer iteration.
    for (index, site) in sites.iter().enumerate() {
        let enclosing: Box<[*const LoopSite]> = sites.iter().enumerate()
            .filter(|(other, outer)| *other != index && outer.header <= site.header && site.backedge <= outer.backedge && outer.is_admitted())
            .map(|(_, outer)| std::ptr::from_ref(outer))
            .collect();
        let _ = site.enclosing.set(enclosing);
    }
    for (pc, site) in pcs.into_iter().zip(sites.iter()) {
        records[pc].handler = loop_jump_row() as *const ();
        let placed = records[pc].set_loop_site(site);
        debug_assert!(placed, "the site's address fits 48 bits");
        if site.hookable {
            records[site.header as usize].call_link.set((pc - site.header as usize) as u16);
        }
    }
    (sites, rejections)
}
