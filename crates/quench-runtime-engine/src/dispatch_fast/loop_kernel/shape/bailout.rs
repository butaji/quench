//! Guarded loop headers and early-exit bailout spans inside kernel bodies.
use super::*;
use quench_runtime::staged::meaning_facts as facts;

/// Maximum forward bailout branches tracked inside a single kernel body.
const MAX_BAILOUTS: usize = 4;

/// Returns the leading invariant loop-exit guard at `header`, if any.
pub(super) fn header_guard(
    decoded: &[WideInstruction],
    header: usize,
    backedge: usize,
) -> Option<HeaderGuard> {
    let op = crate::compiled::decoded(decoded[header]);
    let (register, taken, truth) = facts::jump_if_parts(op.as_ref())?;
    (decoded[header].jump_target() as usize == backedge + 1).then_some(HeaderGuard {
        register,
        continue_when_truthy: !taken,
        truth,
    })
}

/// Finds non-overlapping forward compare-jump bailout spans `(branch_k, target_k)` in
/// `decoded[test + 1..backedge]` whose fallthrough block is control-flow isolated.
pub(super) fn bailout_spans(
    decoded: &[WideInstruction],
    header: usize,
    test: usize,
    backedge: usize,
) -> Vec<(usize, usize)> {
    let body_start = test + 1;
    let body = &decoded[body_start..backedge];
    let mut spans = Vec::new();
    let mut k = 0;
    while k < body.len() && spans.len() < MAX_BAILOUTS {
        let ins = body[k];
        if facts::is_compare_jump_operation(crate::compiled::decoded(ins).as_ref())
            && NumberRelation::from_operator(ins.binary_operator_field()).is_some()
            && let Some(target) = (ins.jump_target() as usize).checked_sub(body_start)
            && k + 1 < target
            && target <= body.len()
            && is_isolated_span(decoded, header, backedge, body_start + k + 1, body_start + target)
        {
            spans.push((k, target));
            k = target;
            continue;
        }
        k += 1;
    }
    spans
}

/// Returns `true` iff no jump in `decoded[header..backedge]` outside `[span_start..span_end)`
/// targets inside `[span_start..span_end)`.
fn is_isolated_span(
    decoded: &[WideInstruction],
    header: usize,
    backedge: usize,
    span_start: usize,
    span_end: usize,
) -> bool {
    for (pc, &ins) in decoded[header..backedge].iter().enumerate() {
        let abs = header + pc;
        if (abs >= span_start && abs < span_end) || !ins.op().control_flow_layout().jumps() {
            continue;
        }
        let target = ins.jump_target() as usize;
        if target >= span_start && target < span_end {
            return false;
        }
    }
    true
}

/// Collects written registers in `pre` and the non-bailout instructions of `body`.
pub(super) fn written_skipping(
    decoded: &[WideInstruction],
    pre_start: usize,
    test: usize,
    backedge: usize,
    registers: usize,
    spans: &[(usize, usize)],
) -> Option<BitSet> {
    let mut out = BitSet::new(registers);
    for &ins in &decoded[pre_start..test] {
        for register in ins.written_registers() {
            out.checked_insert(usize::from(register))?;
        }
    }
    for (k, &ins) in decoded[test + 1..backedge].iter().enumerate() {
        if spans.iter().any(|&(s, e)| s < k && k < e) {
            continue;
        }
        for register in ins.written_registers() {
            out.checked_insert(usize::from(register))?;
        }
    }
    Some(out)
}

/// Resolves loop guard, test compare-jump, bailout spans, and written registers for `Shape::of`.
pub(super) fn prepare_shape(
    decoded: &[WideInstruction],
    registers: usize,
    header: usize,
    backedge: usize,
    allow_bailouts: bool,
) -> Option<(Option<HeaderGuard>, usize, NumberRelation, Vec<(usize, usize)>, BitSet)> {
    let guard = allow_bailouts
        .then(|| header_guard(decoded, header, backedge))
        .flatten();
    let pre_start = header + usize::from(guard.is_some());
    let (test, relation) = find_loop_test(decoded, pre_start, backedge)?;
    let spans = allow_bailouts
        .then(|| bailout_spans(decoded, header, test, backedge))
        .unwrap_or_default();
    if allow_bailouts && guard.is_none() && spans.is_empty() {
        return None;
    }
    let written = written_skipping(decoded, pre_start, test, backedge, registers, &spans)?;
    (!guard.is_some_and(|g| written.contains(usize::from(g.register))))
        .then_some((guard, test, relation, spans, written))
}

fn find_loop_test(
    decoded: &[WideInstruction],
    pre_start: usize,
    backedge: usize,
) -> Option<(usize, NumberRelation)> {
    let test = pre_start
        + decoded[pre_start..backedge]
            .iter()
            .position(|ins| ins.op().control_flow_layout().jumps())?;
    let jump = decoded[test];
    if !quench_runtime::staged::compare_jump(jump.op()) || jump.jump_target() as usize != backedge + 1 {
        return None;
    }
    Some((test, NumberRelation::from_operator(jump.binary_operator_field())?))
}
