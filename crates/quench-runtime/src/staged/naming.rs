//! A function's inferred name as a staged operation: a function record of a proved exact shape
//! whose own `name` still holds the empty string takes the name's string in that slot and moves
//! to the shape that records the original name (`ShapeTransition::FunctionName`). The interpreter
//! runs it on `Concrete`, as the add plan's reading of the same edge.
//!
//! The edge (before-shape, after-shape, name slot) is the one the VM's slow arm made for this
//! site, and shapes' transitions are append-only, so a resolved edge needs no dependency: the row
//! proves what varies per function, the before-shape (which fixes the name slot's attributes and
//! that the shape already records an original name, so no construction memo needs clearing), its
//! plain storage, the store gate of the function record space, and that the slot holds the empty
//! string the VM keeps (`empty`, a word the caller reads from the dispatch payload or the VM).

use super::add::{Edge, admitted};
use super::entry::plain_value;
use super::object::Form;
use super::{ArenaStage, StagedRecordSpace};
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use crate::typed_ir::Type;

/// The storage form the name slot is in: a slot below the inline count is packed or an arena run
/// as the record says at run time; any other is an arena run. The slot already holds a value, so
/// no room is needed, unlike an add (`add_plan::Transition::form`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn name_form(slot: u16) -> Form {
    if usize::from(slot) < OBJECT.inline_property_count {
        Form::Either
    } else {
        Form::Arena
    }
}

/// Names the function whose `Object` part is at `record` (function record `record_id`): where it
/// holds the edge's before-shape, plain storage, an empty name in the edge's slot and the function
/// space's store gate admits the write, `name` replaces the empty name and the record moves to the
/// edge's after-shape; `None` (leaving at `miss`, before any write) otherwise. The name is written
/// before the shape, as the add row writes its value, so no reader sees the shape without it. `fact` is
/// the name's type (`Type::ANY` where no caller knows one).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn set_function_name<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    record_id: S::Word,
    (edge, empty): (Edge<S::Word>, S::Word),
    (form, fact): (Form, Type),
    name: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let payload = admitted(
        stage,
        StagedRecordSpace::Function,
        record,
        record_id,
        edge.before,
        name,
        miss,
    )?;
    let current = plain_value(stage, record, edge.slot, miss)?;
    let moved = stage.sub(current, empty);
    let unnamed = stage.eq_imm(moved, 0u32);
    stage.guard(unnamed, miss)?;
    super::add::write_added(stage, record, payload, edge, (form, fact), name, miss)
}
