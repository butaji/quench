//! The growth of a growing array's store (`ElementStore::grow`): a key past the array's length makes room through the
//! growth edge (`Homes::grow`). The store row decides the branch (`ElementFrame::growth_within`) and writes in place
//! through the frame's ordinary element write (`elements::write_element`); this module holds only the edge.
use super::*;

use crate::compiled::object_slots::Emit;

/// A growing array's store past its length: the growth edge `edge` makes room for the 64-bit `key` (an int32 key
/// sign-extended, an integral Number's exact value) among the array's words, which the int32 `length` bounds (`key` in
/// `0..length` stores in place). `absent` is the hole word the growth fills in.
#[derive(Debug, Clone, Copy)]
pub struct ElementGrow {
    pub edge: ir::FuncRef,
    /// The growing array's register: its values are read after the growth, which may move them.
    pub register: Register,
    pub array: ir::Value,
    pub length: ir::Value,
    pub key: ir::Value,
    pub absent: ir::Value,
}

/// The growth edge of a store past the length: a cold call (`Homes::grow`) makes room for the key and writes the
/// element's `word` itself. The word is the call's argument and dies there, so nothing lives across the call: a store
/// whose value the caller wrote again after the call spilled it on both paths (navier-stokes' `set_bnd`: 80 of its 588
/// instructions moved spilled values).
pub(super) fn grow_element<H: Homes>(
    stage: &mut Emit<'_, '_>,
    homes: &mut H,
    grow: ElementGrow,
    place: staged::sealed::Place,
    word: ir::Value,
) {
    debug_assert_eq!(
        place.offset, 0,
        "a growing array's element is the word its key indexes"
    );
    let element = staged::closed_access::element_word(stage.builder, place.held, word);
    let past = closed_code::cold_block(stage.builder);
    let settled = stage.builder.create_block();
    closed_code::jump(stage.builder, past, &[]);
    stage.builder.switch_to_block(past);
    homes.grow(stage.builder, grow, element);
    closed_code::jump(stage.builder, settled, &[]);
    stage.builder.switch_to_block(settled);
}
