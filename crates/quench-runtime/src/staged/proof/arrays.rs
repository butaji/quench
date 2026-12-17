//! The direct-array record a guard proves once, and the header read every array row starts from.

use super::*;
use crate::staged::ArenaStage;

/// A direct array's record, proved once (`guard`): the value's tag names a direct array and the
/// record table it indexes is present. Every array row (`elements::flagged_backing`,
/// `elements::array_length`, `builtins::is_plain_array`, ...) starts from one, so the two tests
/// live here alone. The field is private: a record is addressed only past this proof.
pub type ArrayRecord<W> = Proved<W, tag::ArrayRecord>;

impl<W: Copy> Proved<W, tag::ArrayRecord> {
    /// The single direct-array proof: `base` is a direct array among the array records (whose
    /// family table is present), else leave at `miss`; its record.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn guard<S: ArenaStage<Word = W>>(
        stage: &mut S,
        base: W,
        miss: S::Miss,
        edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
        stage.guard(is_array, miss)?;
        Self::resolve_direct(stage, base, miss, edge)
    }

    /// Split on the family once. Only the array arm receives the record proof.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn branch<S: ArenaStage<Word = W>>(
        stage: &mut S,
        base: W,
        miss: S::Miss,
        edge: &FactEdge<'_>,
        array: impl FnOnce(&mut S, Self) -> Option<W>,
        other: impl FnOnce(&mut S) -> Option<W>,
    ) -> Option<W> {
        let direct = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
        stage.choose_leaving(
            direct,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let record = Self::resolve_direct(stage, base, miss, edge)?;
                array(stage, record)
            },
            other,
        )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn resolve_direct<S: ArenaStage<Word = W>>(
        stage: &mut S,
        base: W,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let present = super::super::stage::family_base::<S, super::super::elements::ArrayRecords>(stage);
        let present = stage.ne_imm(present, 0u32);
        stage.guard(present, miss)?;
        Some(Proved::new_proved(super::super::elements::array_record(stage, base)))
    }
    /// The proved record.
    #[inline]
    pub fn record(self) -> W {
        self.word()
    }
    /// The embedded object is addressable only after proving the array and its table.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn object<S: Stage<Word = W>>(self, stage: &mut S) -> W {
        stage.add_imm(self.word(), crate::heap::NATIVE_ARRAY_LAYOUT.object_offset as u64)
    }

    /// The backing's header of the proved array where its record holds no extras (the plain
    /// payload word is the header, `elements::array_header`), else leave at `miss`: one load
    /// gives the plain test and the header.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn plain_header<S: ArenaStage<Word = W>>(
        self,
        stage: &mut S,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<W> {
        let object = self.object(stage);
        let inline = super::super::object::inline_storage(stage, object);
        let backed = stage.not(inline);
        stage.guard(backed, miss)?;
        super::super::elements::array_header(stage, self.word(), miss)
    }
}
