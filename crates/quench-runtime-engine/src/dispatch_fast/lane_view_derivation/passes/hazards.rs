//! The accumulator hazards a fusion leaves: the changed records that can leave a plain reader
//! without its carry, and the plain handler that reads the register instead.
use super::*;

/// Each potential producer needs either its original kind or the extent
/// of its replacement, never both. Only script lanes with readers need it.
pub(super) enum Source {
    Original(RowKind),
    Fused(usize),
}

impl Source {
    pub(super) fn hazard(&self, current: RowKind, pc: usize, publishes: bool) -> bool {
        match *self {
            Self::Original(kind) => kind != current,
            Self::Fused(last) => last >= pc || (last + 1 == pc && !publishes),
        }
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
