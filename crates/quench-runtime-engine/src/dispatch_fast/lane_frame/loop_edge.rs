//! A loop's edges as the staged `BackEdge` row over the lane's frame: a loop site's backward jump and the
//! arrival at the header record a site holds. The row's poll (`Frame::safepoint`) spends the lane's fuel at
//! the jump and tests the stack floor at an arrival; its count (`Frame::count_edge`) takes the loop's tier
//! turn, and where that takes none the edge continues plainly: the jump to the header, the arriving record's
//! own handler.

use super::*;

/// Which loop edge a `BackEdge` row runs at, and the tier that takes its turn.
#[derive(Clone, Copy)]
pub(crate) enum EdgeAt {
    /// A loop site's backward jump (`loop_jump_miss`).
    Jump(*const LoopSite),
    /// The arrival at a loop site's held header (`loop_header_miss`).
    Header(*const LoopSite),
}

/// The loop edge a `BackEdge` row polls and counts at, and the turn its count took where the edge does not
/// continue plainly: a `LoopAttempt` whose `Declined` runs the header as a declined entry.
pub(crate) struct LoopEdge {
    cx: *mut LaneContext,
    ip: Ip,
    at: EdgeAt,
    turn: Option<LoopAttempt>,
}

impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    /// This frame running the loop edge `at` of the record at `ip`.
    #[inline]
    pub(crate) fn at_loop_edge(self, cx: *mut LaneContext, ip: Ip, at: EdgeAt) -> Self {
        let edge = LoopEdge {
            cx,
            ip,
            at,
            turn: None,
        };
        Self {
            edge: Some(edge),
            ..self
        }
    }

    /// The turn the edge's count took; `None` where it took none or its poll failed.
    pub(crate) fn loop_turn(self) -> Option<LoopAttempt> {
        self.edge.and_then(|edge| edge.turn)
    }

    /// The edge's poll: one unit of the lane's fuel at a jump, the stack floor at an arrival. A frame at no
    /// edge polls nothing.
    #[inline]
    pub(super) fn edge_poll(&self) -> Option<()> {
        let Some(edge) = &self.edge else {
            return Some(());
        };
        let stopped = match edge.at {
            EdgeAt::Jump(_) => script_fuel_out(edge.cx),
            EdgeAt::Header(_) => script_below_floor(edge.cx),
        };
        (!stopped).then_some(())
    }

    /// The edge's count: the loop's tier turn (`jump_turn`, `header_turn`), `Some` where it takes none.
    pub(super) fn edge_count(&mut self) -> Option<()> {
        let r = self.registers;
        let edge = self.edge.as_mut()?;
        let (cx, ip) = (edge.cx, edge.ip);
        // SAFETY: the site is the running record's, which outlives the row.
        edge.turn = match edge.at {
            EdgeAt::Jump(site) => jump_turn(cx, r, ip, unsafe { &*site }),
            EdgeAt::Header(site) => header_turn(cx, r, ip, unsafe { &*site }),
        };
        edge.turn.is_none().then_some(())
    }
}

/// A loop site's turn at its held header: a ready body enters first (`enter_loop_body`), then the active
/// region of a site that still enters, from the header; `None` runs the header's own record.
fn header_turn(cx: *mut LaneContext, r: Registers, ip: Ip, site: &LoopSite) -> Option<LoopAttempt> {
    match loop_body::enter_loop_body(cx, r, ip, site) {
        None | Some(LoopAttempt::Declined) => {}
        attempt => return attempt,
    }
    // The body's attempt may have raised the floor (`note_allocation`).
    if script_below_floor(cx) || !site.enters() {
        return None;
    }
    let region = site.region_in(&unsafe { vm(cx) }.specializations().borrow())?;
    Some(loop_native_in_lane(cx, r, ip, ip, site, &region))
}

/// A loop site's turn at its backward jump: `None` takes the plain jump. A refused, deferring or
/// interpreting site jumps; one backing off after declined entries runs the header as a declined entry
/// does (`LoopSite::note_decline`); a ready body enters first (`enter_loop_body`), then the region.
fn jump_turn(cx: *mut LaneContext, r: Registers, ip: Ip, site: &LoopSite) -> Option<LoopAttempt> {
    if (site.inside_admitted_loop() && loop_tier::defers_to_enclosing(site, r))
        || site.interprets(cx, r)
    {
        // A loop no compile ever pays for takes its plain jump from now on, counting nothing.
        if site.never_pays() {
            loop_retire_in_lane(cx, ip, site);
        }
        return None;
    }
    if site.skips_entry() {
        return Some(LoopAttempt::Declined);
    }
    match loop_body::enter_loop_body(cx, r, ip, site) {
        None | Some(LoopAttempt::Declined) => {}
        attempt => return attempt,
    }
    // A loop whose body is still to come keeps its backward jump, which a loop no region runs would
    // otherwise retire before the body is planned.
    let lane_methods = unsafe { vm(cx) }.programs.js_jit_lane_methods_enabled();
    let memo = unsafe { vm(cx) }.specializations();
    if lane_methods && site.body.borrow().pending() && site.region_in(&memo.borrow()).is_none() {
        return None;
    }
    region_turn(cx, r, ip, site)
}

/// The site's region turn: a loop no region runs retires to its plain jump, or leaves to a body
/// (`loop_body::offer_body`) where an instruction or call no region runs stops it; otherwise its native
/// code runs from the header.
fn region_turn(cx: *mut LaneContext, r: Registers, ip: Ip, site: &LoopSite) -> Option<LoopAttempt> {
    let retire = || {
        loop_retire_in_lane(cx, ip, site);
        None
    };
    if site.promotion_only {
        return retire();
    }
    if site
        .analysis_failure
        .is_some_and(|failure| !failure.is_call_boundary())
    {
        return rejected_turn(cx, r, ip, site);
    }
    if !site.may_run_natively(unsafe { vm(cx) }.heap_reads().memory_policy()) {
        return retire();
    }
    let memo = unsafe { vm(cx) }.specializations();
    let found = site.region_in(&memo.borrow());
    let region = match found {
        Some(region) => region,
        None => match loop_tier::method_call_region_in_lane(cx, site) {
            Some(region) => publish_site_region(memo, site, region),
            None if loop_body::offer_body(cx, r, site) => return None,
            None => {
                site.entering.set(false);
                return retire();
            }
        },
    };
    // SAFETY: the site records the distance to a validated jump target.
    let header = unsafe { ip.byte_offset(site.jump) };
    Some(loop_native_in_lane(cx, r, ip, header, site, &region))
}

/// Publishes the region `loop_tier::method_call_region_in_lane` built for `site` to the memo, and returns it
/// shared: the turn runs it while the memo may evict it. The memo is borrowed only around the lookup and the
/// publish, never across the build.
fn publish_site_region(
    memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>,
    site: &LoopSite,
    region: crate::compiled::LoopRegion,
) -> std::rc::Rc<crate::compiled::LoopRegion> {
    let region = std::rc::Rc::new(region);
    let key = memo.borrow().region_key(site.function, site.header);
    if let Some(key) = key {
        memo.borrow_mut().publish_region(key, std::rc::Rc::clone(&region));
    }
    region
}

/// The turn of a site whose loop holds an instruction no region runs: a body runs what it can natively
/// and leaves at the rest (`loop_body::offer_body`); without one, the site retires to its plain jump.
fn rejected_turn(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    site: &LoopSite,
) -> Option<LoopAttempt> {
    if !loop_body::offer_body(cx, r, site) {
        loop_retire_in_lane(cx, ip, site);
    }
    None
}
