use super::*;

/// Counts one reference call at `site`, and the target it reached when the call resolved to one.
pub(super) fn note_reference_call_site(
    context: &CallContext,
    site: u64,
    native: bool,
    same_artifact_direct: bool,
    target_function: Option<usize>,
    target_same_artifact_native: bool,
) {
    let Some(counts) = reference_call_site_counts(context, site) else {
        return;
    };
    bump_call_site_counts(counts, native, same_artifact_direct);
    if let Some(function) = target_function {
        let mut targets = counts.targets.borrow_mut();
        bump_target_counts(
            target_counts_entry(&mut targets, function),
            native,
            target_same_artifact_native,
        );
    }
}

/// The diagnostic counters of `site`, or `None` when the site has no slot in this program.
fn reference_call_site_counts(
    context: &CallContext,
    site: u64,
) -> Option<&ReferenceCallSiteDiagnostics> {
    let site = usize::try_from(site).ok()?;
    if context.reference_call_sites.is_null() || site >= context.reference_call_site_count {
        return None;
    }
    // SAFETY: diagnostic call sites are a stable vector owned by the compiled
    // program for the full native invocation, and generated ids are assigned
    // from that vector at compile time.
    Some(unsafe { &*context.reference_call_sites.add(site) })
}

/// Adds one call to a site's totals, split by whether a native entry ran it.
fn bump_call_site_counts(
    counts: &ReferenceCallSiteDiagnostics,
    native: bool,
    same_artifact_direct: bool,
) {
    let mut updated = counts.counts.get();
    updated.total = updated.total.saturating_add(1);
    if native {
        updated.native = updated.native.saturating_add(1);
    } else {
        updated.fallback = updated.fallback.saturating_add(1);
    }
    if same_artifact_direct {
        updated.same_artifact_direct = updated.same_artifact_direct.saturating_add(1);
    }
    counts.counts.set(updated);
}

/// The counter for `function` in a site's target list, appended zeroed on first sight.
fn target_counts_entry(
    targets: &mut Vec<ReferenceCallTargetCounts>,
    function: usize,
) -> &mut ReferenceCallTargetCounts {
    let index = match targets
        .iter()
        .position(|target| target.function == function)
    {
        Some(index) => index,
        None => {
            targets.push(ReferenceCallTargetCounts {
                function,
                ..ReferenceCallTargetCounts::default()
            });
            targets.len() - 1
        }
    };
    &mut targets[index]
}

/// Adds one call to a target's totals, and to its same-artifact native total when it applies.
fn bump_target_counts(
    target: &mut ReferenceCallTargetCounts,
    native: bool,
    same_artifact_native: bool,
) {
    target.total = target.total.saturating_add(1);
    if native {
        target.native = target.native.saturating_add(1);
    }
    if native && same_artifact_native {
        target.same_artifact_native = target.same_artifact_native.saturating_add(1);
    }
}
