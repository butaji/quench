//! The direct-array record a guard proves once, and the header read every array row starts from.

use super::*;
use crate::staged::ArenaStage;

/// A direct array's record, proved once (`guard`): the value's tag names a direct array and the
/// record table it indexes is present. Every array row (`elements::flagged_backing`,
/// `elements::array_length`, `builtins::is_plain_array`, ...) starts from one, so the two tests
/// live here alone. The field is private: a record is addressed only past this proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct ArrayRecord<W>(W);

impl<W: Copy> ArrayRecord<W> {
    /// The single direct-array proof: `base` is a direct array among the array records (whose
    /// family table is present), else leave at `miss`; its record.
    #[inline(always)]
    pub fn guard<S: ArenaStage<Word = W>>(
        stage: &mut S,
        base: W,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let is_array = super::super::value::is_kind(stage, base, super::super::value::Kind::DirectArray);
        stage.guard(is_array, miss)?;
        let present = super::super::stage::family_base::<S, super::super::elements::ArrayRecords>(stage);
        let present = stage.ne_imm(present, 0u32);
        stage.guard(present, miss)?;
        Some(ArrayRecord(super::super::elements::array_record(stage, base)))
    }
    /// The proved record.
    #[inline]
    pub fn record(self) -> W {
        self.0
    }
    /// The embedded object is addressable only after proving the array and its table.
    #[inline(always)]
    pub(crate) fn object<S: Stage<Word = W>>(self, stage: &mut S) -> W {
        stage.add_imm(self.0, crate::heap::NATIVE_ARRAY_LAYOUT.object_offset as u64)
    }

    /// The backing's header of the proved array where its record holds no extras (the plain
    /// payload word is the header, `elements::array_header`), else leave at `miss`: one load
    /// gives the plain test and the header.
    #[inline(always)]
    pub fn plain_header<S: ArenaStage<Word = W>>(
        self,
        stage: &mut S,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<W> {
        use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
        let object = self.object(stage);
        let inline = super::super::object::inline_storage(stage, object);
        let backed = stage.not(inline);
        stage.guard(backed, miss)?;
        let word = stage.load_u64(
            super::super::region::Region::Payload.mutable(),
            self.0,
            ARRAY.elements_offset as i32,
        );
        let plain = super::super::object::plain_payload(stage, word);
        stage.guard(plain, miss)?;
        let run =
            super::super::stage::id_of_bits::<_, super::super::elements::ElementRuns>(stage, word);
        Some(super::super::elements::element_run(stage, run))
    }
}
