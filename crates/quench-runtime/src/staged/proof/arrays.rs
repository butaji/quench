//! The direct-array record a guard proves once, and the header read every array row starts from.

use super::*;

/// A direct array's record, proved once (`guard`): the value's tag names a direct array and the
/// record table it indexes is present. Every array row (`elements::flagged_backing`,
/// `elements::array_length`, `builtins::is_plain_array`, ...) starts from one, so the two tests
/// live here alone. The field is private: a record is addressed only past this proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct ArrayRecord<W>(W);

impl<W: Copy> ArrayRecord<W> {
    /// The single direct-array proof: `base` is a direct array among the records at
    /// `record_base` (which is present), else leave at `miss`; its record.
    #[inline(always)]
    pub fn guard<S: Stage<Word = W>>(
        stage: &mut S,
        record_base: W,
        base: W,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<Self> {
        let is_array = super::super::value::is_direct_array(stage, base);
        stage.guard(is_array, miss)?;
        let present = stage.ne_imm(record_base, 0u32);
        stage.guard(present, miss)?;
        Some(ArrayRecord(super::super::elements::array_record(
            stage,
            record_base,
            base,
        )))
    }
    /// The proved record.
    #[inline(always)]
    pub fn record(self) -> W {
        self.0
    }
    /// The backing's header of the proved array where its record holds no extras (the plain
    /// payload word is the header, `elements::array_header`), else leave at `miss`: one load
    /// gives the plain test and the header.
    #[inline(always)]
    pub fn plain_header<S: Stage<Word = W>>(
        self,
        stage: &mut S,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<W> {
        use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
        let object = stage.add_imm(self.0, ARRAY.object_offset as u64);
        let inline = super::super::object::inline_storage(stage, object);
        let backed = stage.not(inline);
        stage.guard(backed, miss)?;
        let header = stage.load_u64(
            super::super::region::Region::Payload.mutable(),
            self.0,
            (ARRAY.elements_offset + ARRAY.elements_header_offset) as i32,
        );
        let plain = super::super::object::plain_payload(stage, header);
        stage.guard(plain, miss)?;
        Some(header)
    }

    /// The backing's header of a backed array whose payload is either plain or ordinary `extras`
    /// (`exotic_access_mask == 0` and none of `blocking_facts` set), else leave at `miss`.
    #[cfg_attr(not(stencil_build), inline)]
    #[cfg_attr(stencil_build, inline(always))]
    pub fn writable_header<S: Stage<Word = W>>(
        self,
        stage: &mut S,
        blocking_facts: u8,
        miss: S::Miss,
        _edge: &FactEdge<'_>,
    ) -> Option<W> {
        use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
        let object = stage.add_imm(self.0, ARRAY.object_offset as u64);
        let inline = super::super::object::inline_storage(stage, object);
        let backed = stage.not(inline);
        stage.guard(backed, miss)?;
        let payload = stage.load_u64(
            super::super::region::Region::Payload.mutable(),
            self.0,
            (ARRAY.elements_offset + ARRAY.elements_header_offset) as i32,
        );
        let plain = super::super::object::plain_payload(stage, payload);
        stage.choose_leaving(
            plain,
            #[inline(always)]
            |_| Some(payload),
            #[inline(always)]
            |stage| extras_array_header(stage, object, payload, blocking_facts, miss),
        )
    }
}

/// Validates an array's `extras` (`exotic_access_mask` & `blocking_facts`) and reads its header.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
pub(crate) fn extras_array_header<S: Stage>(
    stage: &mut S,
    object: S::Word,
    payload: S::Word,
    blocking_facts: u8,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let extras = super::super::object::has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let aux = super::super::object::aux_word(stage, object);
    let exotic = stage.and_imm(aux, u64::from(OBJECT.exotic_access_mask));
    let ordinary = stage.eq_imm(exotic, 0u32);
    stage.guard(ordinary, miss)?;
    let extras = super::super::object::extras_pointer(stage, payload);
    let facts = stage.load_u8(
        super::super::region::Region::Payload.mutable(),
        extras,
        OBJECT.extras_element_facts_offset as i32,
    );
    let blocked = stage.and_imm(facts, u64::from(blocking_facts));
    let free = stage.eq_imm(blocked, 0u32);
    stage.guard(free, miss)?;
    Some(stage.load_u64(
        super::super::region::Region::Payload.mutable(),
        extras,
        (ARRAY.extras_elements_offset + ARRAY.elements_header_offset) as i32,
    ))
}
