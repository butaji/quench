//! The resolution of a loop site's backward jump miss (`loop_jump_miss`): the edge's poll and count, the
//! site's turn, and the header record the lane continues at.

use super::*;
use crate::dispatch_fast::lane_frame::{EdgeAt, LaneFrame};

/// `loop_jump_miss`: runs the site's backward jump edge, takes its turn where the site has one, and
/// otherwise continues at the header with the record the site holds there.
pub(crate) fn resolve_loop_jump_miss(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    let site = i.loop_site();
    let header = jump_header(ip, site);
    let mut frame = LaneFrame::<ACC_NONE>::new(r, Carried::script_in(cx, view)).at_loop_edge(cx, ip, EdgeAt::Jump(site));
    let before = site.taken.get();
    let continued = loop_edge_step(&mut frame);
    if site.diagnostics.is_on() && site.taken.get() == before {
        let extra = &site.counters.uncounted_backedges;
        extra.set(extra.get().saturating_add(1));
    }
    if continued {
        return RowOutcome::Continue(r, header, Carried::script_in(cx, view));
    }
    let Some(attempt) = frame.loop_turn() else {
        return RowOutcome::Frame(safepoint_at(ip, header, Slot::unset()));
    };
    match attempt.resumed(cx, r) {
        Some(resumed) => RowOutcome::Resume(resumed),
        None => header_outcome(cx, r, header, site),
    }
}

/// The header record's own handler, as the site holds it: the held row runs at `header`, which
/// the backward jump does not try again through `loop_header_miss`. Where the site holds no
/// row, the record runs as the interpreter's.
fn header_outcome(cx: *mut LaneContext, r: Registers, header: Ip, site: &LoopSite) -> RowOutcome {
    let held = site.header_row.get();
    // No row, or a retired site's (`RETIRED_HEADER`): no record to run.
    if held.kind() == RowKind::NONE || held.kind() == RETIRED_HEADER.kind() {
        return RowOutcome::Continue(r, header, Carried::script(cx));
    }
    RowOutcome::Sibling(held)
}
