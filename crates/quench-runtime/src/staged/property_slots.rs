//! The own-slot reads of a proved receiver (`run_owned`): through the layout the frame kept, or
//! the one a read proves and keeps, one compare of the record's auxiliary word where the form is
//! a plain arena run.

use quench_rows::ShapeId;

use super::super::Stage;
use super::super::ic::{self, Reached};
use super::super::object::{Form, Layout, read_slot_value};
use super::{Owner, PropertyFrame};
use crate::typed_ir::Representation;
use crate::staged::ArenaStage;

/// The value at `slot` of `owner`'s object, which must have exact `shape` and keep its values in
/// a plain wide arena run: one compare of the record's auxiliary word, whose storage-form bits
/// (inline, extras, narrow) are all clear in that form, proves both, as the interpreter's formed
/// read does (`object::formed_own_layout`); the frame keeps the shape and the run. Only a direct
/// object's record keeps those bits current: a function's record is read through `kept_slot`.
#[inline(always)]
pub(super) fn formed_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct, shape): (Owner, bool, u32),
    at: &Reached<S::Word, S::Cond>,
    (slot, rep, storage_len): (u16, Representation, usize),
    miss: S::Miss,
) -> Option<S::Word> {
    // The word the receiver's header read, where it read one.
    let word = at.auxiliary.unwrap_or_else(
        #[inline(always)]
        || {
            super::super::object::header_u32(
                stage,
                super::super::region::Region::ShapeWord.mutable(),
                at.record,
                crate::heap::NATIVE_OBJECT_LAYOUT.auxiliary_offset,
            )
        },
    );
    let same = {
        let shape = stage.shape_site(shape);
        stage.eq_imm(word, shape)
    };
    stage.guard(same, miss)?;
    let shaped = super::super::Shaped::of_guard(at.record);
    frame.prove_shape(stage, owner, (shape, shaped), direct);
    let layout = keep_arena_layout(stage, frame, owner, (shape, shaped), at.record, storage_len);
    Some(read_slot_value(stage, layout, slot, rep))
}

/// Keeps `owner`'s object under `key` as the plain arena run of its payload, which the record's
/// proof `shaped` covers, and returns that layout for the read.
#[inline(always)]
fn keep_arena_layout<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owner: Owner,
    (key, shaped): (ShapeId, super::super::Shaped<S::Word>),
    record: S::Word,
    storage_len: usize,
) -> Layout<S::Word, S::Cond> {
    let payload = stage.load_u64(
        super::super::region::Region::Payload.mutable(),
        record,
        crate::heap::NATIVE_OBJECT_LAYOUT.payload_offset as i32,
    );
    let layout = Layout {
        slots: super::super::object::Slots::Flat(super::super::object::arena_run(stage, payload)),
        storage_len,
    };
    frame.keep_layout(owner, (key, shaped.fact()), layout);
    layout
}

/// The value at `slot` of `owner`'s object of exact `shape`, through the layout the frame kept
/// where it covers the slot, else the one this read proves and keeps.
#[inline(always)]
pub(super) fn kept_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, shape): (Owner, ShapeId),
    at: &Reached<S::Word, S::Cond>,
    (slot, form, storage_len, rep): (u16, Form, usize, Representation),
    miss: S::Miss,
) -> Option<S::Word> {
    let layout = match frame
        .kept_layout(owner, shape)
        .filter(|layout| usize::from(slot) < layout.storage_len)
    {
        Some(layout) => layout,
        None => {
            let layout = ic::slot_layout(stage, at, form, storage_len, miss)?;
            frame.keep_layout(
                owner,
                (
                    shape,
                    at.shaped
                        .expect("a slot read follows the guard of its shape")
                        .fact(),
                ),
                layout,
            );
            layout
        }
    };
    Some(read_slot_value(stage, layout, slot, rep))
}

/// The value at `slot` of `owner`'s object whose layout id is `word`, read as `rep` says (a raw
/// double's slot boxes its double, as `formed_slot` does): through the layout the frame kept for
/// its shape, else one compare of the id proves the shape and the storage form, whose layout the
/// read keeps, testing no form bit. The layout id proves the exact shape, and the slot's type is
/// the dependency the compiled code holds on it (`NativeFieldLoad::slot_dependency`).
#[inline(always)]
pub(super) fn word_formed_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    (word, form): (u32, Option<u32>),
    (slot, rep, storage_len): (u16, Representation, usize),
    miss: S::Miss,
) -> Option<S::Word> {
    let shape = ic::layout_shape(word);
    if frame.proven_shape(stage, owner).map(|(proven, _)| proven) == Some(shape)
        && let Some(layout) = frame
            .kept_layout(owner, shape)
            .filter(|layout| usize::from(slot) < layout.storage_len)
    {
        return Some(read_slot_value(stage, layout, slot, rep));
    }
    let shaped = ic::guard_layout(stage, at, word, miss)?;
    // A form the site fixed is the layout's own: a constant, not a read of the layout table.
    let bits = form.unwrap_or_else(|| ic::layout_form(word));
    frame.prove_shape(stage, owner, (shape, shaped), direct);
    let formed = Reached {
        formed: Some(bits),
        shaped: Some(shaped),
        ..*at
    };
    let layout = ic::slot_layout(stage, &formed, ic::form_of_layout(word), storage_len, miss)?;
    frame.keep_layout(owner, (shape, shaped.fact()), layout);
    Some(read_slot_value(stage, layout, slot, rep))
}

/// Continues where `owner`'s object has the layout an ahead image names by `id`
/// (`ic::SYMBOLIC_SHAPE`, `ImageWord::Layout`): a plain arena run of the construction's exact
/// shape under its prototype. A proof the frame holds emits nothing; else the record's own word is
/// compared once with the id the loader resolved, which proves the shape, the form and the link
/// together, and the proof is kept under `id`.
#[inline(always)]
pub(in crate::staged) fn guard_receiver_layout<S: Stage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (owner, direct): (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    id: ShapeId,
    miss: S::Miss,
) -> Option<super::super::Shaped<S::Word>> {
    if let Some((proven, fact)) = frame.proven_shape(stage, owner)
        && proven == id
    {
        return Some(super::super::Shaped::by_fact(at.record, fact));
    }
    let shaped = ic::guard_image_layout(stage, at, id.word() & !ic::SYMBOLIC_SHAPE, miss)?;
    frame.prove_shape(stage, owner, (id, shaped), direct);
    Some(shaped)
}

/// The value at `slot` of `owner`'s object of the ahead image's layout `id` (`guard_receiver_layout`):
/// through the run the frame kept, else the arena run the layout proves, which the frame keeps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn image_layout_slot<S: ArenaStage, F: PropertyFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    owned: (Owner, bool),
    at: &Reached<S::Word, S::Cond>,
    key: u32,
    (slot, rep, storage_len): (u16, Representation, usize),
    miss: S::Miss,
) -> Option<S::Word> {
    let (owner, id) = (owned.0, ShapeId::from_word(key | ic::SYMBOLIC_SHAPE));
    if frame.proven_shape(stage, owner).map(|(proven, _)| proven) == Some(id)
        && let Some(layout) = frame
            .kept_layout(owner, id)
            .filter(|layout| usize::from(slot) < layout.storage_len)
    {
        return Some(read_slot_value(stage, layout, slot, rep));
    }
    let shaped = guard_receiver_layout(stage, frame, owned, at, id, miss)?;
    let layout = keep_arena_layout(stage, frame, owner, (id, shaped), at.record, storage_len);
    Some(read_slot_value(stage, layout, slot, rep))
}
