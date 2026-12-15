//! OSR diagnostics of a lane view's loop sites: the coverage, outcomes and declines of its loops.

use super::*;

impl LaneView {
    /// OSR tier coverage and outcomes, for opt-in JIT diagnostics.
    pub fn osr_diagnostics(&self, specializations: &crate::vm::specializations::Specializations) -> OsrDiagnostics {
        let mut sites: Vec<OsrSiteDiagnostics> =
            self.loops.iter().map(|site| osr_site_diagnostics(site, specializations)).collect();
        sites.sort_unstable_by_key(|site| (site.header_pc, site.backedge_pc));
        OsrDiagnostics {
            plain_backward_jump_sites: self.plain_backward_jump_sites,
            admitted_sites: self.loops.iter().filter(|site| site.is_admitted()).count(),
            promotion_only_sites: self.loops.iter().filter(|site| site.promotion_only).count(),
            currently_compiled_sites: self
                .loops
                .iter()
                .filter(|site| site.tier.borrow().is_published())
                .count(),
            runs: self.loop_total(|site| site.tier.borrow().runs as u64),
            declines: std::array::from_fn(|index| {
                self.loop_total(|site| site.declines[index].get())
            }),
            sites,
        }
    }

    /// The sum of `count` over every loop site.
    fn loop_total<T: std::iter::Sum>(&self, count: impl Fn(&LoopSite) -> T) -> T {
        self.loops.iter().map(count).sum()
    }
}

/// One loop site's OSR diagnostics: its region, status, and run facts.
fn osr_site_diagnostics(
    site: &LoopSite,
    specializations: &crate::vm::specializations::Specializations,
) -> OsrSiteDiagnostics {
    let call_boundary_pcs = site.region_in(specializations).map_or_else(
        || site.call_boundary_pcs.to_vec(),
        |region| region.call_boundary_pcs(),
    );
    let deferred_call = !call_boundary_pcs.is_empty();
    let tier = site.tier.borrow();
    OsrSiteDiagnostics {
        header_pc: site.header,
        backedge_pc: site.backedge,
        status: if site.promotion_only {
            OsrSiteStatus::PromotionOnly
        } else if site
            .analysis_failure
            .is_some_and(|failure| failure.is_call_boundary())
        {
            OsrSiteStatus::CallBoundary
        } else if site.analysis_failure.is_some() {
            OsrSiteStatus::Rejected
        } else {
            OsrSiteStatus::Admitted
        },
        failure: site.analysis_failure,
        call_boundary_pcs,
        admitted: site.is_admitted(),
        deferred_call,
        tier_threshold_reached: site.is_hot(),
        iterations: tier.iterations,
        runs: tier.runs as u64,
        analysis_rejection: site.analysis_failure.map(|failure| failure.reason),
        declines: std::array::from_fn(|index| site.declines[index].get()),
    }
}
