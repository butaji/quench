//! Reference callouts' diagnostics: the per-site notes of a reference callout's target, the counts a
//! compiled call records where its target is the same artifact's or its own instance's.

use super::*;

pub(super) fn note_reference_call_site(context: &CallContext, site: u64, state: &CalloutState) {
    let Ok(site) = usize::try_from(site) else {
        return;
    };
    if context.reference_call_sites.is_null() || site >= context.reference_call_site_count {
        return;
    }
    // SAFETY: diagnostic call sites are a stable vector owned by the compiled
    // program for the full native invocation, and generated ids are assigned
    // from that vector at compile time.
    let counts = unsafe { &*context.reference_call_sites.add(site) };
    let hits = &state.hits;
    let mut updated = counts.counts.get();
    updated.total = updated.total.saturating_add(1);
    if hits.native {
        updated.native = updated.native.saturating_add(1);
    } else {
        updated.fallback = updated.fallback.saturating_add(1);
    }
    if hits.same_artifact_direct {
        updated.same_artifact_direct = updated.same_artifact_direct.saturating_add(1);
    }
    counts.counts.set(updated);
    if let Some(function) = state.reference_target_function {
        note_reference_target(&counts.targets, function, hits);
    }
}

/// Counts one call of the target `function` at a site, adding its record on first use.
pub(super) fn note_reference_target(
    targets: &std::cell::RefCell<Vec<ReferenceCallTargetCounts>>,
    function: usize,
    hits: &TargetHits,
) {
    let mut targets = targets.borrow_mut();
    let target_index = targets
        .iter()
        .position(|target| target.function == function)
        .unwrap_or_else(|| {
            targets.push(ReferenceCallTargetCounts {
                function,
                ..ReferenceCallTargetCounts::default()
            });
            targets.len() - 1
        });
    let target = &mut targets[target_index];
    target.total = target.total.saturating_add(1);
    if hits.native {
        target.native = target.native.saturating_add(1);
    }
    if hits.native && hits.same_artifact_native {
        target.same_artifact_native = target.same_artifact_native.saturating_add(1);
    }
}

/// Tells the compiled artifact that the call's site reached `function` of its own instance.
pub(super) fn note_same_instance_target(context: &CallContext, site: u64, function: Option<u32>) {
    if let Some(function) = function
        && !context.compiled.is_null()
        && let Ok(site) = usize::try_from(site)
    {
        // SAFETY: the running artifact outlives its own call.
        unsafe { &*context.compiled }.note_indirect_target(site, function);
    }
}

/// Notes the same-instance compiled target a call enters: the root that keeps its function cell
/// alive, its counts, and the native call's hit.
pub(super) fn note_direct_target<const DIAGNOSTICS: bool>(
    context: &CallContext,
    state: &mut CalloutState,
    (callee, compiled, function): (Value, &Rc<CompiledProgram>, usize),
) {
    state.direct_target_root = Some(unsafe { &mut *context.vm.cast::<Vm>() }.hold_root(callee));
    if DIAGNOSTICS {
        state.reference_target_function = Some(function);
        state.hits.same_artifact_direct =
            !context.compiled.is_null() && std::ptr::eq(context.compiled, Rc::as_ptr(compiled));
        state.hits.same_artifact_native = state.hits.same_artifact_direct;
    }
    state.hits.native = true;
}
