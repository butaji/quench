//! The growth of a growing array's store (`ElementStore::grow`): a key past the array's length makes room through the
//! growth edge (`Homes::grow`), and the write goes on among the values the header then holds. The store row's two
//! paths (in place, and grown) share the write (`write_element`).
use super::*;
use quench_runtime::staged::optic::{ElementLens, Lens};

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

/// The write of `word` at `index` among `elements`: the element's place, past the word the key indexes.
pub(super) fn write_element(
    stage: &mut Emit<'_, '_>,
    elements: ir::Value,
    index: ir::Value,
    place: staged::sealed::Place,
    value: quench_facts::held::StoredValue<ir::Value>,
) {
    let address = staged::sealed::element(stage, elements, index);
    ElementLens(place).put(stage, address, value);
}

/// A growing array's store of `word` at `grow`'s key, which lies past the length word where `grow` says: a key inside
/// it writes in place, and a key past it calls the growth edge (`Homes::grow`), which writes the element's word
/// itself. The word is the cold call's argument and dies there, so nothing lives across the call: a store whose
/// value the caller wrote again after the call spilled it on both paths (navier-stokes' `set_bnd`: 80 of its 588
/// instructions moved spilled values). Either way the key lies within the length when it writes, so its int32
/// index is its narrowing.
pub(super) fn store_past_length<H: Homes>(
    stage: &mut Emit<'_, '_>,
    homes: &mut H,
    grow: ElementGrow,
    place: staged::sealed::Place,
    value: quench_facts::held::StoredValue<ir::Value>,
) {
    let word = value.word();
    let within = staged::closed_access::wide_in_bounds(stage.builder, grow.key, grow.length);
    let index = staged::closed_access::narrowed_index(stage.builder, grow.key);
    let in_place = stage.builder.create_block();
    let past = closed_code::cold_block(stage.builder);
    let settled = stage.builder.create_block();
    branch(stage.builder, within, in_place, past);
    stage.builder.switch_to_block(in_place);
    let elements = homes.grown_values(stage.builder, grow.register);
    write_element(stage, elements, index, place, value);
    closed_code::jump(stage.builder, settled, &[]);
    stage.builder.switch_to_block(past);
    debug_assert_eq!(
        place.offset, 0,
        "a growing array's element is the word its key indexes"
    );
    let element = staged::closed_access::element_word(stage.builder, place.held, word);
    homes.grow(stage.builder, grow, element);
    closed_code::jump(stage.builder, settled, &[]);
    stage.builder.switch_to_block(settled);
}
