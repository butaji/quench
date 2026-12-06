//! The `osr` member of the `QUENCH_TRACE=js-jit` report: the loop sites, their declines and
//! their first rejection.

use super::*;
use crate::vm::engine_types::{OsrDiagnostics, OsrSiteDiagnostics, OsrSiteStatus, RegionDecline};

fn site_status_name(status: OsrSiteStatus) -> &'static str {
    match status {
        OsrSiteStatus::Admitted => "admitted",
        OsrSiteStatus::CallBoundary => "call-boundary",
        OsrSiteStatus::PromotionOnly => "promotion-only",
        OsrSiteStatus::Rejected => "rejected",
    }
}

/// The `osr` member: the diagnostics' totals and one object per loop site.
pub(super) fn write_osr(out: &mut impl Write, osr: &OsrDiagnostics) -> io::Result<()> {
    write!(out, ",\"osr\":")?;
    write_object(
        out,
        &[
            ("plain_backward_jump_sites", &osr.plain_backward_jump_sites),
            ("admitted_sites", &osr.admitted_sites),
            ("promotion_only_sites", &osr.promotion_only_sites),
            ("compile_attempts", &osr.compile_attempts),
            ("compile_successes", &osr.compile_successes),
            ("currently_compiled_sites", &osr.currently_compiled_sites),
            ("native_entry_attempts", &osr.native_entry_attempts),
            ("native_region_runs", &osr.native_region_runs),
            ("tier_ups", &osr.tier_ups),
            ("body_runs", &osr.body_runs),
            ("entry_guard_misses", &osr.entry_guard_misses),
            ("exits", &osr.exits),
            ("widenings", &osr.widenings),
        ],
        false,
    )?;
    write_declines(out, &osr.declines)?;
    write_list(out, "sites", &osr.sites, write_osr_site)?;
    write!(out, "}}")
}

/// Why loop regions were not entered at their headers, by reason (`RegionDecline`): only the
/// reasons that occurred.
fn write_declines(out: &mut impl Write, declines: &[u64; RegionDecline::COUNT]) -> io::Result<()> {
    write!(out, ",\"declines\":{{")?;
    let mut first = true;
    for (reason, count) in RegionDecline::ALL.iter().zip(declines) {
        if *count == 0 {
            continue;
        }
        write!(
            out,
            "{}\"{}\":{count}",
            if first { "" } else { "," },
            reason.name()
        )?;
        first = false;
    }
    write!(out, "}}")
}

fn write_osr_site(out: &mut impl Write, site: &OsrSiteDiagnostics) -> io::Result<()> {
    let status = format!("\"{}\"", site_status_name(site.status));
    write_object(
        out,
        &[
            ("header_pc", &site.header_pc),
            ("backedge_pc", &site.backedge_pc),
            ("status", &status),
            ("admitted", &site.admitted),
            ("deferred_call", &site.deferred_call),
            ("tier_threshold_reached", &site.tier_threshold_reached),
            ("lane_backedge_count", &site.lane_backedge_count),
        ],
        false,
    )?;
    write_declines(out, &site.declines)?;
    write_list(
        out,
        "call_boundary_pcs",
        &site.call_boundary_pcs,
        |out, pc| write!(out, "{pc}"),
    )?;
    write_failure(out, site)?;
    write_members(
        out,
        &[
            ("compile_attempts", &site.compile_attempts),
            ("compile_successes", &site.compile_successes),
            ("native_entry_attempts", &site.native_entry_attempts),
            ("native_region_runs", &site.native_region_runs),
            ("entry_guard_misses", &site.entry_guard_misses),
            ("exits", &site.exits),
            ("widenings", &site.widenings),
        ],
    )?;
    write!(out, "}}")
}

/// The `failure_pc` and `failure_reason` members: the site's first rejection, or null.
fn write_failure(out: &mut impl Write, site: &OsrSiteDiagnostics) -> io::Result<()> {
    write!(out, ",\"failure_pc\":")?;
    match site.failure {
        Some(failure) => {
            write!(out, "{},\"failure_reason\":", failure.pc)?;
            write_json_string(out, rejection_name(failure.reason))?;
        }
        None => write!(out, "null,\"failure_reason\":null")?,
    }
    Ok(())
}
