//! The liveness analyses the lowering passes run over `Scratch`'s buffers. The transfer
//! table and the successor table are filled in place, so an analysis allocates only the live
//! sets it returns.

use super::{
    MethodArguments, ROOT_MAP_REGISTERS, RegisterSet, analyze_wide_with, budget, transfer,
};
use crate::bytecode::{FieldSite, Function, Successors, Superinstruction};

/// The buffers a liveness analysis takes out and gives back, owned by whoever runs analyses one
/// after another (the compiler's `CompileScratch`), so the tables keep their storage between them.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Each instruction's (uses, definitions) masks (`transfers_into`).
    pub(crate) transfers: Vec<(RegisterSet, RegisterSet)>,
    /// The successor table of the code being analysed (`Successors::refill`).
    pub(crate) successors: Successors,
    /// The transfers narrowed to one word, and to two, for a solve at that width (`analyze_narrowed`).
    pub(crate) narrowed_word: Vec<(u64, u64)>,
    pub(crate) narrowed_pair: Vec<(u128, u128)>,
}

impl Scratch {
    /// Keeps `transfers`, a finished transfer table, as the next analysis's buffer.
    pub(crate) fn recycle_transfers(&mut self, mut transfers: Vec<(RegisterSet, RegisterSet)>) {
        transfers.clear();
        if transfers.capacity() > self.transfers.capacity() {
            self.transfers = transfers;
        }
    }

    /// Keeps `successors`, a finished successor table, as the next analysis's buffer.
    pub(crate) fn recycle_successors(&mut self, successors: Successors) {
        self.successors = successors;
    }
}

/// Fills `out` with each instruction's (uses, definitions) masks, as `liveness::transfers`
/// derives them, when the function's registers fit the masks and the budget admits it; whether
/// it did. `out` is left empty otherwise.
pub(crate) fn transfers_into(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
    out: &mut Vec<(RegisterSet, RegisterSet)>,
) -> bool {
    let admitted = function.registers <= ROOT_MAP_REGISTERS && budget::admits(function);
    out.clear();
    if admitted {
        out.extend(
            function
                .instructions()
                .map(|instruction| transfer(instruction, methods, fields, superinstructions)),
        );
    }
    admitted
}

/// `liveness::analyze`, with its transfer table and successor table in `scratch`'s buffers.
pub(crate) fn analyze_with(
    function: &Function,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut Scratch,
) -> Option<Vec<RegisterSet>> {
    let mut transfers = std::mem::take(&mut scratch.transfers);
    let live = if transfers_into(function, methods, fields, superinstructions, &mut transfers) {
        let mut successors = std::mem::take(&mut scratch.successors);
        successors.refill(function);
        let live = analyze_wide_with(function, &transfers, &successors, scratch);
        scratch.recycle_successors(successors);
        Some(live)
    } else {
        None
    };
    scratch.recycle_transfers(transfers);
    live
}
