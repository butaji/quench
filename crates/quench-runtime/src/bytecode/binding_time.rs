//! The binding time of each operand and immediate: a location, a site, or a static constant,
//! which the instruction's division (Ershov's) reads. Kept as one block, since it re-derives
//! every field's binding time from the layout tables.

use super::*;

impl ImmediateRole {
    /// An index into a side table whose entry names the registers its op reads (a method site, a
    /// superinstruction), so the instruction alone fixes none of them.
    pub const fn indexes_reads(self) -> bool {
        matches!(self, Self::MethodSiteIndex | Self::SuperinstructionIndex)
    }
}
