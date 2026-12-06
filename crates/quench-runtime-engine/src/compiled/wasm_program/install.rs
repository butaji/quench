use super::*;

/// Under `--b-jit`, each callable function's baseline stitched rows. A callee whose stitch fails
/// leaves the callable set, and the set is settled once it stops shrinking. Otherwise there are none.
pub(super) fn baseline_stitches(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    settled: &WasmSettled,
    base_only: bool,
) -> Vec<Option<Vec<u8>>> {
    if !base_only {
        return Vec::new();
    }
    let mut callable = BitSet::from_fn(settled.plans.len(), |index| settled.plans[index].is_some());
    loop {
        let codes: Vec<Option<Vec<u8>>> = (0..settled.count)
            .map(|index| baseline_rows(analysis, code, settled, &callable, index))
            .collect();
        let kept = BitSet::from_fn(codes.len(), |index| codes[index].is_some());
        if kept == callable {
            break codes;
        }
        callable = kept;
    }
}

/// One callable function's baseline stitched rows, when it is still callable and stitches.
pub(super) fn baseline_rows(
    analysis: &Analysis<'_>,
    code: &ResidualProgram,
    settled: &WasmSettled,
    callable: &BitSet,
    index: usize,
) -> Option<Vec<u8>> {
    if !callable.contains(index) {
        return None;
    }
    let full_plan = settled.full_plans[index].as_ref()?;
    let admitted = admission::specialize(admission::UnitRequest {
        kind: admission::UnitKind::Wasm,
        facts: Default::default(),
    })
    .compiled()?;
    let residual = WasmSpecializer {
        index,
        plans: &settled.plans,
        full_plan,
        reference_site_ids: &settled.references.site_ids[index],
        admitted,
        tier: WasmTierChoice::Baseline {
            analysis,
            memory_slot: settled.memory_slot,
            entry_cells: &settled.entry_cells,
            callable,
        },
    }
    .specialize(code);
    match residual.ok()? {
        WasmResidual::Rows(rows) => Some(rows),
        WasmResidual::Compiled(..) => None,
    }
}

/// Fills each entry cell with its entry's address, or zero when the function has no entry.
pub(super) fn publish_entries(
    entry_cells: &[std::cell::Cell<usize>],
    entries: &[Option<usize>],
    base: usize,
) {
    for (cell, entry) in entry_cells.iter().zip(entries) {
        cell.set(entry.map_or(0, |entry| base + entry));
    }
}

/// The table of the functions' body addresses, zero where a function has no body.
pub(super) fn body_table(offsets: &[Option<usize>], base: usize) -> Box<[usize]> {
    offsets
        .iter()
        .map(|offset| offset.map_or(0, |offset| base + offset))
        .collect()
}

/// The installed functions: the planned ones with an entry, numbered by position, with their
/// entry addresses at `base`.
pub(super) fn installed_functions(
    plans: Vec<Option<Plan>>,
    entries: Vec<Option<usize>>,
    base: usize,
    positions: &mut [u32],
) -> Box<[CompiledFunction]> {
    plans
        .into_iter()
        .zip(entries)
        .enumerate()
        .filter_map(|(index, (plan, entry))| Some((index, plan?, entry?)))
        .enumerate()
        .map(|(position, (index, plan, entry))| {
            positions[index] = position as u32;
            // SAFETY: the entry was compiled with the `WasmEntry` signature in
            // the host's default calling convention.
            let entry = unsafe { std::mem::transmute::<usize, WasmEntry>(base + entry) };
            CompiledFunction {
                entry,
                params: plan.params,
                result: plan.result,
                native_entries: std::cell::Cell::new(0),
                direct_reference_entries: std::cell::Cell::new(0),
            }
        })
        .collect()
}
