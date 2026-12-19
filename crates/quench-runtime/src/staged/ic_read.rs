//! The property-read primitives an inline-cache op list runs over the reached record: the holder and constant reads a
//! prototype answers take, the layout guards and their slot reads, and the decoding of a layout id. Each is generic over
//! `Stage`, so the interpreter (`Concrete`) and the native tiers (`Emit`, the stencils) run the one definition.

use quench_edge::{LayoutId, ShapeId};

use super::Shaped;
use super::ic::Reached;
use super::object::{
    Form, Layout, arena_run, extras_record, has_extras, inline_storage, own_layout,
    proto_link, read_slot_value,
};
use super::region::Region;
use super::{ArenaStage, Stage};
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use crate::typed_ir::Rep;

/// Slot addressing requires a proved receiver. A prototype step drops this
/// evidence, and the next guard must establish it for the new record.
#[derive(Clone, Copy)]
pub(super) struct SlotReceiver<W, C> {
    pub(super) shaped: Shaped<W>,
    inline: Option<C>,
    auxiliary: Option<W>,
    formed: Option<u32>,
}

impl<W: Copy, C: Copy> Reached<W, C> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn slot_receiver(&self) -> Option<SlotReceiver<W, C>> {
        Some(SlotReceiver {
            shaped: self.shaped?,
            inline: self.inline,
            auxiliary: self.auxiliary,
            formed: self.formed,
        })
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn formed_receiver(&self, shaped: Shaped<W>, bits: u32) -> SlotReceiver<W, C> {
        SlotReceiver {
            shaped,
            inline: self.inline,
            auxiliary: self.auxiliary,
            formed: Some(bits),
        }
    }
}

/// The value the hint `(guard, value)` records for the object part at `record`: `None` (leaving
/// at `miss`) where the record's layout (`Object::guard_word`: the interned pair of its whole
/// auxiliary word, the exact shape with its storage form, and its prototype link and flags)
/// differs. One compare of the layout id proves the shape and the prototype together.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn holder_read<S: Stage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    guard: u64,
    value: u64,
    miss: S::Miss,
) -> Option<S::Word> {
    guard_layout_word(stage, at, guard, miss)?;
    Some(site_word(stage, value))
}

/// The own field the getter hint `(guard, slot)` records for the object part at `record`: `None`
/// (leaving at `miss`) where the record's layout word differs from `guard` (`holder_read`'s
/// compare). The field is then the tagged slot `LoadSlot` reads, as a getter's own-field return is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn getter_own_read<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    guard: u64,
    slot: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    let shaped = guard_layout_word(stage, at, guard, miss)?;
    load_slot(
        stage,
        SlotReceiver {
            shaped,
            inline: at.inline,
            auxiliary: at.auxiliary,
            formed: None,
        },
        (slot, Rep::Tagged),
        Form::Either,
        usize::from(slot) + 1,
        miss,
    )
}

/// The value the own-constant hint `(record, value)` records for the object part at `at`:
/// `None` (leaving at `miss`) for any record but the hinted one. A receiver that is always one
/// object, whose slot the code reads and nothing rewrites (an enum, a namespace, a module's
/// exports, a configuration object), reads as its value: one compare of the record's address.
/// Two objects of one layout (two enums with the same members) share a layout but never a record.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn own_constant_read<S: Stage>(
    stage: &mut S,
    at: S::Word,
    record: u64,
    value: u64,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = stage.site(record);
    let same = stage.eq_imm(at, record);
    stage.guard(same, miss)?;
    Some(site_word(stage, value))
}

/// Materialize a per-site operand as a word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn site_word<S: Stage>(stage: &mut S, bits: u64) -> S::Word {
    let zero = stage.constant(0);
    let bits = stage.site(bits);
    stage.add_imm(zero, bits)
}

/// The value the string hint `value` records for the receiver word `word`: `None` (leaving at
/// `miss`) for any receiver but a direct string.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn string_read<S: Stage>(
    stage: &mut S,
    word: S::Word,
    value: u64,
    miss: S::Miss,
) -> Option<S::Word> {
    let string = super::value::is_kind(stage, word, super::value::Kind::DirectString);
    stage.guard(string, miss)?;
    Some(site_word(stage, value))
}

/// The value the number hint `value` records for the receiver word `word`: `None` (leaving at
/// `miss`) for any receiver but a Number, an int32 or a binary64.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn number_read<S: Stage>(
    stage: &mut S,
    word: S::Word,
    value: u64,
    miss: S::Miss,
) -> Option<S::Word> {
    let (double, integer) = super::value::number_classes(stage, word);
    let number = stage.any(integer, double);
    stage.guard(number, miss)?;
    Some(site_word(stage, value))
}

/// `IcOp::GuardShape`: continues where the reached record's exact shape is `shape`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub fn guard_shape<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    shape: ShapeId,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    let exact = entry_shape_word(stage, at);
    let same = {
        let shape = stage.shape_site(shape);
        stage.eq_imm(exact, shape)
    };
    stage.guard(same, miss)?;
    Some(Shaped::of_guard(at.record))
}

/// `IcOp::GuardShapeFormed`: continues where the reached record's whole auxiliary word is `shape` with no
/// storage-form bit, the plain arena run (`object::proved_own_layout` of form bits 0).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn guard_shape_formed<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    shape: ShapeId,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    let word = at.auxiliary.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || super::object::aux_word(stage, at.record),
    );
    let same = {
        let shape = stage.shape_site(shape);
        stage.eq_imm(word, shape)
    };
    stage.guard(same, miss)?;
    Some(Shaped::of_guard(at.record))
}

/// A direct receiver's shape and the storage accepted by a dynamic own
/// read are projections of the same word. Only the inline bit can vary.
/// When the stage knows a form, keep its full decoder (including extras).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn guard_either_layout<S: ArenaStage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    shape: ShapeId,
    storage_len: usize,
    miss: S::Miss,
) -> Option<(Shaped<S::Word>, Layout<S::Word, S::Cond>)> {
    let word = at.auxiliary?;
    let shaped = guard_shape(stage, at, shape, miss)?;
    let layout = super::object::formed_own_layout(
        stage, at.record, word, Form::Either, storage_len, miss,
    )?;
    Some((shaped, layout))
}

/// `IcOp::GuardLayout`: continues where the reached record's layout id is `id`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn guard_layout<S: Stage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    id: LayoutId,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    guard_layout_word(stage, at, u64::from(id.raw()), miss)
}

/// Holder and getter guards carry the site operand at full word width.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn guard_layout_word<S: Stage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    id: u64,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    let loaded = at.word.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || layout_id(stage, at.record),
    );
    let same = {
        let id = stage.site(id);
        stage.eq_imm(loaded, id)
    };
    stage.guard(same, miss)?;
    Some(Shaped::of_guard(at.record))
}

/// `IcOp::GuardImageLayout`: continues where the reached record's layout id is the one an ahead
/// image's loader resolves for field guard key `key` (`ImageWord::Layout`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn guard_image_layout<S: Stage>(
    stage: &mut S,
    at: &Reached<S::Word, S::Cond>,
    key: u32,
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    let loaded = at.word.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || layout_id(stage, at.record),
    );
    let same = {
        let id = stage.image_word(super::stage::ImageWord::Layout, key);
        stage.eq_imm(loaded, id)
    };
    stage.guard(same, miss)?;
    Some(Shaped::of_guard(at.record))
}

/// The record's layout id (`Object::layout_id`), the one header word it keeps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn layout_id<S: Stage>(stage: &mut S, record: S::Word) -> S::Word {
    stage.load_u32(
        Region::ShapeWord.mutable(),
        record,
        OBJECT.layout_offset as i32,
    )
}

/// The storage-form bits of layout `id`, read from its interned entry: a fact of the id, so a
/// specializer folds it at compile time. `id` is one a record's layout matched (an interned
/// id, its entry readable with no bound test).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn layout_form(id: LayoutId) -> u32 {
    crate::heap::layouts::word(id) as u32 & FORM_BITS
}

/// The exact shape of layout `id` (`Object::exact_shape`), any word (`layouts::auxiliary`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn layout_shape(id: LayoutId) -> ShapeId {
    ShapeId::from_raw(crate::heap::layouts::auxiliary(id) & !UNSHAPED_BITS)
}

/// The auxiliary bits an exact shape leaves out: the storage form, a fact of the layout that no
/// field read or store asks.
pub(crate) const UNSHAPED_BITS: u32 = FORM_BITS;

/// Every storage-form bit of an auxiliary word.
pub(crate) const FORM_BITS: u32 = OBJECT.inline_form | OBJECT.extras_form | OBJECT.narrow_form;

/// The `Form` layout `id` names: a fact of the id (its auxiliary word's form bits), so a caller
/// holding the id at compile time passes it and the stage emits no run-time form test. Plain
/// inline values are `Packed`, a plain arena run is `Arena`. A narrow run and values with extras
/// have no `Form` of their own: a formed read takes them from the id (`proved_own_layout`), and
/// the fallback reads them as `Either`. An id past the table names no layout and reads as `Arena`,
/// which no guard of a cleared hint admits. Reads the auxiliary word, which bounds its id.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn form_of_layout(id: LayoutId) -> Form {
    form_of_bits(crate::heap::layouts::auxiliary(id) & FORM_BITS)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn form_of_bits(bits: u32) -> Form {
    match bits {
        0 => Form::Arena,
        bits if bits == OBJECT.inline_form => Form::Packed,
        _ => Form::Either,
    }
}

/// `IcOp::LoadSlot`: the value at `slot` of the reached record.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn load_slot<S: ArenaStage>(
    stage: &mut S,
    at: SlotReceiver<S::Word, S::Cond>,
    (slot, rep): (u16, Rep),
    form: Form,
    storage_len: usize,
    miss: S::Miss,
) -> Option<S::Word> {
    let layout = slot_layout(stage, at, form, storage_len, miss)?;
    Some(read_slot_value(stage, layout, slot, rep))
}

/// The layout `IcOp::LoadSlot` reads through: the reached record's, whose shape is guarded
/// and keeps `storage_len` values in `form`. A caller that proved it before reads through it
/// again instead of proving it twice (`property::kept_slot`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn slot_layout<S: ArenaStage>(
    stage: &mut S,
    at: SlotReceiver<S::Word, S::Cond>,
    form: Form,
    storage_len: usize,
    miss: S::Miss,
) -> Option<Layout<S::Word, S::Cond>> {
    let shaped = at.shaped;
    if let Some(bits) = at.formed
        && let Some(layout) = super::object::proved_own_layout(stage, shaped, bits, storage_len)
    {
        return Some(layout);
    }
    if let Some(word) = at.auxiliary {
        return super::object::formed_own_layout(stage, shaped.record(), word, form, storage_len, miss);
    }
    let inline = at.inline.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || inline_storage(stage, shaped.record()),
    );
    own_layout(
        stage,
        shaped.record(),
        inline,
        form,
        storage_len,
        miss,
    )
}

/// Keep the whole word while proving the shape. Only direct objects maintain
/// the storage bits here. A prototype step starts with a fresh record.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn retain_layout<S: ArenaStage>(
    stage: &mut S,
    at: &mut Reached<S::Word, S::Cond>,
    direct: bool,
) {
    if direct && at.shape.is_none() && at.auxiliary.is_none() {
        at.auxiliary = Some(super::object::aux_word(stage, at.record));
    }
}

/// The reached record's exact shape word: the caller's where it holds one, else loaded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn shape_word<S: ArenaStage>(stage: &mut S, at: &Reached<S::Word, S::Cond>) -> S::Word {
    at.shape.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || {
            let word = at.auxiliary.unwrap_or_else(
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                || super::object::aux_word(stage, at.record),
            );
            super::object::recorded_shape(stage, word)
        },
    )
}

/// The reached record's shape word as field-cache read guards compare it, masking out
/// `OBJECT.entry_unshaped` (storage-form bits and `CONSTANT_FORM`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn entry_shape_word<S: ArenaStage>(stage: &mut S, at: &Reached<S::Word, S::Cond>) -> S::Word {
    at.shape.unwrap_or_else(
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        || {
            let word = at.auxiliary.unwrap_or_else(
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                || super::object::aux_word(stage, at.record),
            );
            stage.and_imm(word, u64::from(!OBJECT.entry_unshaped))
        },
    )
}

/// `IcOp::PrototypeConstants`: the value `values` pair with the link of `record`'s prototype.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn prototype_constants<S: ArenaStage>(
    stage: &mut S,
    receiver: Shaped<S::Word>,
    values: &[(u32, u64)],
    miss: S::Miss,
) -> Option<S::Word> {
    let link = proto_link(stage, receiver.record());
    let ((first, bits), rest) = values.split_first()?;
    let mut matched = stage.eq_imm(link, u64::from(*first));
    let mut read = stage.constant(*bits);
    for (prototype, bits) in rest {
        let same = stage.eq_imm(link, u64::from(*prototype));
        let candidate = stage.constant(*bits);
        read = stage.select(same, candidate, read);
        matched = stage.any(matched, same);
    }
    stage.guard(matched, miss)?;
    Some(read)
}

/// `IcOp::HolderConstant`: the value the image linked for holder `key`, where `receiver`'s
/// prototype link is the holder's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn holder_constant<S: ArenaStage>(
    stage: &mut S,
    receiver: Shaped<S::Word>,
    key: u32,
    miss: S::Miss,
) -> Option<S::Word> {
    let link = proto_link(stage, receiver.record());
    let holder = stage.image_word(super::stage::ImageWord::HolderLink, key);
    let same = stage.eq_imm(link, holder);
    stage.guard(same, miss)?;
    let value = stage.image_word(super::stage::ImageWord::HolderValue, key);
    Some(stage.imm_word(value))
}

/// `IcOp::LoadPrototypeSlot` of the record at `record`: a prototype's extras keep its values, inline in them or in the
/// arena run they name (`Heap::holder_property_get_flat`, `Object::extras_storage_start`); a record without extras
/// misses.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg_attr(quench_unoptimized, inline(never))]
pub(super) fn prototype_slot<S: ArenaStage>(
    stage: &mut S,
    holder: Shaped<S::Word>,
    slot: u16,
    miss: S::Miss,
) -> Option<S::Word> {
    let record = holder.record();
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let extras = has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let pointer = extras_record(stage, payload);
    let present = stage.ne_imm(pointer, 0u32);
    stage.guard(present, miss)?;
    // Both bases are addresses only: the one the storage form selects is read.
    let start = stage.load_u32(
        Region::Payload.mutable(),
        pointer,
        OBJECT.extras_arena_start_offset as i32,
    );
    let run = arena_run(stage, start);
    let values = stage.add_imm(pointer, OBJECT.extras_inline_values_offset as u64);
    let inline = inline_storage(stage, record);
    let base = stage.select(inline, values, run);
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    Some(stage.load_site(Region::ObjectSlots.mutable(), base, offset))
}
