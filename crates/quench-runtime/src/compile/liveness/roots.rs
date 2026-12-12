//! The register roots of a function: its entry bound and the live masks its collection keeps,
//! derived from one solve of its code (`register_roots_from`, `derive_entry_live_keeping`).
use super::*;

/// Records which functions liveness covers and each covered one's entry bound, each solved once
/// from its own code (a test helper: a lowered function records its roots where it is lowered).
#[cfg(test)]
pub(crate) fn mark_register_roots<'a>(
    functions: impl IntoIterator<Item = &'a mut Function>,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) {
    for function in functions {
        let solved = analyze(function, methods, fields, superinstructions);
        function.register_roots =
            register_roots_from(function, methods, fields, superinstructions, solved);
    }
}

/// `function`'s register roots, given the live sets `solved` that the lowering solved for `function`
/// as it stands (`analyze`, `None` where it was not solved). The entry bound and the masks are both
/// built from `solved`, so the function is solved once; the masks are kept for the first mask ask
/// where a collection would keep them (`RegisterRoots::keep_solved`). Otherwise the bound and the
/// masks are derived on first ask from the program's tables (`ResidualProgram::entry_fill`,
/// `ResidualProgram::shared_register_root_masks`), so a function nothing activates or collects is
/// never analysed.
pub(crate) fn register_roots_from(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
    solved: Option<Vec<RegisterSet>>,
) -> crate::bytecode::RegisterRoots {
    // `RegisterMasks::of` declines over the budget and solves windows past the root map's width.
    let Some(live) =
        solved.filter(|_| budget::admits(function) && function.registers <= ROOT_MAP_REGISTERS)
    else {
        return crate::bytecode::RegisterRoots::new(true);
    };
    debug_assert!(
        analyze(function, methods, fields, superinstructions).as_ref() == Some(&live),
        "the solved live sets match the code"
    );
    let masks = RegisterMasks::new(live);
    let entry = entry_live(function, &masks);
    crate::bytecode::RegisterRoots::with_solved(
        entry,
        (!RegisterMasks::too_large_to_keep(function)).then_some(masks),
    )
}

/// The entry bound of a function whose bound is derived on its first activation: the masks it
/// solves are kept for the first mask ask where a collection would keep them, so that ask does
/// not solve the function again.
pub(crate) fn derive_entry_live_keeping(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> u16 {
    let Some(masks) = RegisterMasks::of(function, methods, fields, superinstructions) else {
        return crate::bytecode::RegisterRoots::ALL_LIVE_AT_ENTRY;
    };
    let entry = entry_live(function, &masks);
    if !RegisterMasks::too_large_to_keep(function) {
        function.register_roots.keep_solved(masks);
    }
    entry
}

/// `function`'s live registers before each instruction, solved at the width `M`, which holds
/// every one of its registers.
pub(in crate::compile) fn live_masks<M: LiveMask>(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
    successors: &crate::bytecode::Successors,
) -> Vec<M> {
    let narrow =
        |(read, written): (RegisterSet, RegisterSet)| (M::narrow(read), M::narrow(written));
    let transfers: Vec<_> = function
        .instructions()
        .map(|instruction| narrow(transfer(instruction, methods, fields, superinstructions)))
        .collect();
    analyze_successors(function, &transfers, successors)
}

/// One past the highest register `live` holds before `function`'s first instruction, and at
/// least its parameters' registers, which a tier's entry reads whether or not the body does;
/// or `RegisterRoots::ALL_LIVE_AT_ENTRY` where its masks bound no register there: a body past
/// the set's width, or one past the liveness budget, whose collection scans every register.
fn entry_live(function: &Function, live: &RegisterMasks) -> u16 {
    if function.registers > ROOT_MAP_REGISTERS || live.is_windowed() {
        return crate::bytecode::RegisterRoots::ALL_LIVE_AT_ENTRY;
    }
    let Some(entry) = live.get(0) else {
        return crate::bytecode::RegisterRoots::ALL_LIVE_AT_ENTRY;
    };
    (0..function.registers)
        .rev()
        .find(|&register| register_in(entry, usize::from(register)))
        .map_or(0, |register| register + 1)
        .max(function.params)
}
