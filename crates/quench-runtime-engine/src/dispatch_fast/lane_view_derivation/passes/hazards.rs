//! The accumulator hazards a fusion leaves: the changed records that can leave a plain reader
//! without its carry, and the plain handler that reads the register instead.
use super::*;

/// Whether the change at `head` can leave the reader at `pc` without the carry it expects.
pub(super) fn hazard(
    fused_last: &[Option<usize>],
    head: usize,
    pc: usize,
    publishes: bool,
) -> bool {
    match fused_last[head] {
        Some(last) if last + 1 < pc => false,
        Some(last) if last + 1 == pc => !publishes,
        _ => true,
    }
}

/// The direction and accumulator field (among `accs`) of the plain row serving `op`
/// that `kind` names, for an instruction whose row depends on its jump's direction.
pub(super) fn plain_served(typed: bool, kind: RowKind, op: u16, accs: &[u8]) -> Option<(bool, u8)> {
    [false, true].into_iter().find_map(|backward| {
        accs.iter()
            .copied()
            .find(|&acc| {
                handler_in_lane(typed, backward, acc, usize::from(op))
                    .is_some_and(|served| kind == served.handler.kind())
            })
            .map(|acc| (backward, acc))
    })
}
