//! Own-record layouts as staged reads: where a record's named values live, given the storage form
//! its shape proved (`formed_own_layout`, `proved_own_layout`) or the record's own words.

use super::*;
use crate::staged::{ArenaStage};

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The layout of the object record at `record`, whose exact shape the caller proved and which
/// holds `storage_len` values in `form`; `inline` is its `inline_storage`.
///
/// An object whose values extras displaced is read where the stage knows it has extras (the
/// interpreter); a specializer leaves through `miss` for it, so its residual handles the two
/// common forms only. A form the site proved is guarded, not decoded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn own_layout<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    inline: S::Cond,
    form: Form,
    storage_len: usize,
    miss: S::Miss,
) -> Option<Layout<S::Word, S::Cond>> {
    let payload = payload_word(stage, record);
    let extras = has_extras(stage, payload);
    layout_of(
        stage,
        record,
        payload,
        inline,
        extras,
        form,
        storage_len,
        miss,
    )
}

/// `own_layout` of the record at `record` whose auxiliary word `word` the caller loaded to prove
/// its exact shape: the word's storage-form bits (`storage_form`) stand for the header's inline
/// flag and the payload's extras tag, so neither is loaded to be tested.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn formed_own_layout<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    word: S::Word,
    form: Form,
    storage_len: usize,
    miss: S::Miss,
) -> Option<Layout<S::Word, S::Cond>> {
    // A stage that decides the form takes the arena run, the common form, on one test.
    let bits = stage.and_imm(
        word,
        u64::from(OBJECT.inline_form | OBJECT.extras_form | OBJECT.narrow_form),
    );
    let arena = stage.eq_imm(bits, 0u32);
    if stage.known(arena) == Some(true) && form != Form::Packed {
        return Some(Layout {
            slots: Slots::Flat(record_run(stage, record)),
            storage_len,
        });
    }
    let extras = storage_form(stage, word, OBJECT.extras_form);
    let inline = storage_form(stage, word, OBJECT.inline_form);
    if stage.known(inline) == Some(true) && stage.known(extras) == Some(false) {
        return Some(Layout { slots: Slots::Packed(Packed::Record(record)), storage_len });
    }
    // A dynamic read supports packed slots and wide arena runs. Both
    // exclusions are in the same word as the shape. Test them together
    // before resolving the arena, without inspecting the packed payload.
    if form == Form::Either && stage.known(inline).is_none() && stage.known(extras).is_none() {
        let exceptional = storage_form(stage, word, OBJECT.extras_form | OBJECT.narrow_form);
        let plain = stage.not(exceptional);
        stage.guard(plain, miss)?;
        return Some(either_layout(stage, record, inline, storage_len));
    }
    let payload = payload_word(stage, record);
    layout_of(
        stage,
        record,
        payload,
        inline,
        extras,
        form,
        storage_len,
        miss,
    )
}

/// A plain record after excluding extras and narrow runs. The inline bit
/// still selects between packed values and a wide arena run.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn either_layout<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    inline: S::Cond,
    storage_len: usize,
) -> Layout<S::Word, S::Cond> {
    let payload = payload_word(stage, record);
    let flat = either_flat(stage, payload, inline);
    Layout {
        slots: Slots::Either { packed: Packed::Record(record), inline, flat },
        storage_len,
    }
}

/// A proved out-of-line run without extras stores the property index in
/// the low word. Object::initialize_out_of_line_properties moves integrity
/// flags into the header before writing the position. A narrow run tags
/// only the high word. Unclassified payloads still go through arena_run.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn record_run<S: ArenaStage>(stage: &mut S, record: S::Word) -> S::Word {
    const _: () = assert!(cfg!(target_endian = "little"));
    const _: () = assert!(OBJECT.narrow_run_tag as u32 == 0);
    let field = IdField::<PropertyValues>::at(OBJECT.payload_offset);
    load_id(stage, Region::Payload.mutable(), record, field).resolve(stage)
}

/// The exact layout or a formed shape guard proved a plain wide run.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn proved_arena_layout<S: ArenaStage>(
    stage: &mut S,
    shaped: super::super::Shaped<S::Word>,
    storage_len: usize,
) -> Layout<S::Word, S::Cond> {
    Layout {
        slots: Slots::Flat(record_run(stage, shaped.record())),
        storage_len,
    }
}

/// The layout of the record at `record` whose whole auxiliary word a guard proved equal to a
/// word with storage-form bits `bits` (`Object::hint_layout`): the form is a static input, so
/// neither the inline flag, the extras tag nor a narrow run is tested. Values behind extras (a
/// watched prototype's, a global object's) are the extras' wide inline values or the run whose
/// start the extras hold, as `extras_slots` reads them. `None` for any other bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn proved_own_layout<S: ArenaStage>(
    stage: &mut S,
    shaped: super::super::Shaped<S::Word>,
    bits: u32,
    storage_len: usize,
) -> Option<Layout<S::Word, S::Cond>> {
    let slots = match bits {
        bits if bits == OBJECT.inline_form => Slots::Packed(Packed::Record(shaped.record())),
        0 => return Some(proved_arena_layout(stage, shaped, storage_len)),
        bits if bits == OBJECT.narrow_form => Slots::Narrow(record_run(stage, shaped.record())),
        bits if bits == OBJECT.extras_form || bits == OBJECT.extras_form | OBJECT.inline_form => {
            let payload = payload_word(stage, shaped.record());
            let pointer = extras_record(stage, payload);
            if bits == OBJECT.extras_form {
                let start = stage.load_u32(
                    Region::Payload.mutable(),
                    pointer,
                    OBJECT.extras_arena_start_offset as i32,
                );
                Slots::Flat(arena_run(stage, start))
            } else {
                Slots::Flat(stage.add_imm(pointer, OBJECT.extras_inline_values_offset as u64))
            }
        }
        _ => return None,
    };
    Some(Layout { slots, storage_len })
}

/// `own_layout` past its loads: `payload` is the record's payload word, `inline` and `extras`
/// its inline flag and extras tag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn layout_of<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    payload: S::Word,
    inline: S::Cond,
    extras: S::Cond,
    form: Form,
    storage_len: usize,
    miss: S::Miss,
) -> Option<Layout<S::Word, S::Cond>> {
    if stage.known(extras) == Some(true) {
        return Some(Layout {
            slots: extras_slots(stage, payload, inline),
            storage_len,
        });
    }
    // The extras test already decided it: one compare of the masked tag, not a second one.
    let plain = stage.not(extras);
    stage.guard(plain, miss)?;
    // Keep the record address so each packed read observes intervening stores.
    let packed = Packed::Record(record);
    Some(Layout {
        slots: plain_slots(stage, payload, packed, inline, form, miss)?,
        storage_len,
    })
}

/// The layout of the object record at `record` whose `storage_len` values the arena holds behind
/// its extras (`Object::extras_storage_start`), as a global object by name does, `inline` being
/// its `inline_storage`: a record without extras, or with its values inline, leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn arena_extras_layout<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    inline: S::Cond,
    storage_len: usize,
    miss: S::Miss,
) -> Option<Layout<S::Word, S::Cond>> {
    let payload = payload_word(stage, record);
    let extras = has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let flat = stage.not(inline);
    stage.guard(flat, miss)?;
    Some(Layout {
        slots: extras_slots(stage, payload, inline),
        storage_len,
    })
}

/// The slots of an object whose payload word points at its extras, which hold the inline
/// values wide or the run's start (`Object::extras_storage_start`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn extras_slots<S: ArenaStage>(
    stage: &mut S,
    payload: S::Word,
    inline: S::Cond,
) -> Slots<S::Word, S::Cond> {
    let pointer = extras_record(stage, payload);
    if stage.known(inline) == Some(true) {
        Slots::Flat(stage.add_imm(pointer, OBJECT.extras_inline_values_offset as u64))
    } else {
        let start = stage.load_u32(
            Region::Payload.mutable(),
            pointer,
            OBJECT.extras_arena_start_offset as i32,
        );
        Slots::Flat(arena_run(stage, start))
    }
}
