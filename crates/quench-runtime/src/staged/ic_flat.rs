//! The inline-cache reads of a receiver whose entry proved its exact shape in flat form (`GuardShape` at `Form::Arena`,
//! `base_region::proofs`): the slot is the arena run's, with no compare of the auxiliary word. The shape-checking read is
//! `ic::own_field`; a stencil's flat row (`quench-bjit/stencils/known_rows.rs`) reads through here.

use crate::staged::ArenaStage;
use super::object::{proved_arena_layout, read_slot};
use crate::typed_ir::Rep;

/// The own field of the object record at `record` whose exact shape and flat form the entry proved: the arena run's slot
/// (`slot`, its byte offset in a stencil's hole), with no compare (the flat arm of `ic::own_field` alone).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[allow(dead_code)] // read by the stencil build (`quench-bjit/stencils/known_rows.rs`)
pub(crate) fn own_field_flat<S: ArenaStage>(
    stage: &mut S,
    shaped: super::Shaped<S::Word>,
    slot: u16,
) -> S::Word {
    let layout = proved_arena_layout(stage, shaped, usize::from(slot) + 1);
    read_slot(stage, layout, slot, Rep::Tagged)
}
