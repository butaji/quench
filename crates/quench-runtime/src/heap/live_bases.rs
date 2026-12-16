//! The side arenas visible to rows over existing heap records. Reading
//! these addresses has no effects, even when an arena has never been used.

use super::Heap;

#[derive(Clone, Copy, Default)]
pub(crate) struct LiveBases {
    pub(crate) extras: u64,
    pub(crate) elements: u64,
    pub(crate) environment: u64,
    pub(crate) latin1: u64,
    pub(crate) wide: u64,
}

impl Heap {
    /// Each field is a plain load, so the row's static table selection
    /// eliminates the loads for every other family.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn live_bases(&self) -> LiveBases {
        LiveBases {
            extras: self.extras_arena.records.live_base() as u64,
            elements: self.element_arena.words.live_base() as u64,
            environment: self.environment_runs.words.live_base() as u64,
            latin1: self.string_arenas.latin1.live_base() as u64,
            wide: self.string_arenas.wide.live_base() as u64,
        }
    }
}
