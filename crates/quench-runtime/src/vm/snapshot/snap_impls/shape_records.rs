//! The shape records of a snapshot: one fixed-width record per shape, and the transition, the
//! key and the attribute bits each record holds.
use super::super::*;
use super::property_key_tag;
use crate::bytecode::Atom;
use std::ops::Range;

/// Stable wire tags for shape transitions.
mod transition_tag {
    pub(super) const ROOT: u8 = 0;
    pub(super) const FUNCTION_NAME: u8 = 1;
    pub(super) const FUNCTION_NAME_RECONFIGURED: u8 = 2;
    pub(super) const FUNCTION_LENGTH_RECONFIGURED: u8 = 3;
    pub(super) const CONSTRUCTED: u8 = 4;
    pub(super) const ADD: u8 = 5;
    pub(super) const DELETE: u8 = 6;
    pub(super) const VACANT: u8 = 7;
    pub(super) const DESCRIPTOR: u8 = 8;
    pub(super) const DICTIONARY: u8 = 9;
    // Older readers must reject a slot accessor instead of decoding it as data.
    pub(super) const ADD_ACCESSOR: u8 = 10;
}

/// The bytes of one shape's record in a snapshot (`shape_record`): fixed-width, so the table
/// reads back as one span with no per-field decoding.
pub(in crate::vm::snapshot) const SHAPE_RECORD: usize = 40;

/// `PropertyKey` kinds in a shape record's flag byte, above the attribute bits.
const KEY_SHIFT: u32 = 4;

/// The two words a property key takes in a shape record: its atom and its value.
fn key_words(key: property_key::PropertyKey) -> (u8, u32, u64) {
    match key {
        property_key::PropertyKey::String(atom) => (property_key_tag::STRING, atom.raw(), 0),
        property_key::PropertyKey::Symbol(symbol) => {
            (property_key_tag::SYMBOL, 0, symbol.to_bits())
        }
        property_key::PropertyKey::Private(home, atom) => {
            (property_key_tag::PRIVATE, atom.raw(), home.to_bits())
        }
    }
}

fn key_of_words(kind: u8, atom: u32, value: u64) -> SnapshotResult<property_key::PropertyKey> {
    Ok(match kind {
        property_key_tag::STRING => property_key::PropertyKey::String(Atom::from_raw(atom)),
        property_key_tag::SYMBOL => property_key::PropertyKey::Symbol(Value::from_bits(value)),
        property_key_tag::PRIVATE => {
            property_key::PropertyKey::Private(Value::from_bits(value), Atom::from_raw(atom))
        }
        _ => return Err(SnapshotError("invalid snapshot property key".into())),
    })
}

/// The attribute flags of a shape record's flag byte (`shape_record`).
const WRITABLE_FLAG: u8 = 1;
const ENUMERABLE_FLAG: u8 = 2;
const CONFIGURABLE_FLAG: u8 = 4;
const ACCESSOR_FLAG: u8 = 8;

/// The record fields, as byte ranges: a shape's parent, storage length, latest child and
/// facts, then its transition's tag, flags, atom, slot, value and extra.
const RECORD_PARENT: Range<usize> = 0..4;
const RECORD_STORAGE_LEN: Range<usize> = 4..8;
const RECORD_LAST_CHILD: Range<usize> = 8..12;
const RECORD_FACTS: Range<usize> = 12..14;
const RECORD_TAG: usize = 14;
const RECORD_FLAGS: usize = 15;
const RECORD_ATOM: Range<usize> = 16..20;
const RECORD_SLOT: Range<usize> = 20..24;
const RECORD_VALUE: Range<usize> = 24..32;
const RECORD_EXTRA: Range<usize> = 32..36;

/// The dictionary trigger codes a record's flag byte holds (`DictionaryTrigger`'s order).
const DICTIONARY_PROTOTYPE_USE: u8 = DictionaryTrigger::PrototypeUse as u8;
const DICTIONARY_MODULE_NAMESPACE: u8 = DictionaryTrigger::ModuleNamespace as u8;

/// The `N` bytes of `record` from `at`, for a field's integer.
fn field_bytes<const N: usize>(record: &[u8; SHAPE_RECORD], at: usize) -> [u8; N] {
    std::array::from_fn(|index| record[at + index])
}

/// The tag, flags, atom, slot, value and extra of one transition record (`transition_fields`).
type TransitionFields = (u8, u8, u32, u32, u64, u32);

/// The tag, flags, atom, slot, value and extra a shape's transition writes (`shape_record`).
fn transition_fields(shape: &Shape) -> TransitionFields {
    match shape.transition {
        ShapeTransition::Root => (transition_tag::ROOT, 0, 0, 0, 0, 0),
        ShapeTransition::FunctionName { name } => {
            (transition_tag::FUNCTION_NAME, 0, name.raw(), 0, 0, 0)
        }
        ShapeTransition::FunctionNameReconfigured => {
            (transition_tag::FUNCTION_NAME_RECONFIGURED, 0, 0, 0, 0, 0)
        }
        ShapeTransition::FunctionLengthReconfigured => {
            (transition_tag::FUNCTION_LENGTH_RECONFIGURED, 0, 0, 0, 0, 0)
        }
        ShapeTransition::Constructed {
            constructor,
            new_target_is_base,
        } => constructed_fields(constructor, new_target_is_base),
        ShapeTransition::Add {
            key,
            slot,
            attributes,
        } => add_fields(key, slot.word(), attributes),
        ShapeTransition::Delete { key, slot } => delete_fields(key, slot.word()),
        ShapeTransition::Vacant => (transition_tag::VACANT, 0, 0, 0, 0, 0),
        ShapeTransition::Descriptor { slot, attributes } => descriptor_fields(slot.word(), attributes),
        ShapeTransition::Dictionary { trigger } => {
            (transition_tag::DICTIONARY, trigger as u8, 0, 0, 0, 0)
        }
    }
}

/// The fields of a constructed shape: its constructor's bits and whether `new.target` is the base.
fn constructed_fields(constructor: Value, new_target_is_base: bool) -> TransitionFields {
    (
        transition_tag::CONSTRUCTED,
        u8::from(new_target_is_base),
        0,
        0,
        constructor.to_bits(),
        0,
    )
}

/// The key, slot and shared attributes of an added property.
fn add_fields(
    key: property_key::PropertyKey,
    slot: u32,
    attributes: crate::vm::AddAttributes,
) -> TransitionFields {
    let (kind, atom, value) = key_words(key);
    (
        if attributes.shape().accessor {
            transition_tag::ADD_ACCESSOR
        } else {
            transition_tag::ADD
        },
        attributes.bits() | kind << KEY_SHIFT,
        atom,
        slot,
        value,
        0,
    )
}

/// The fields of a deleted property: its key and slot.
fn delete_fields(key: property_key::PropertyKey, slot: u32) -> TransitionFields {
    let (kind, atom, value) = key_words(key);
    (
        transition_tag::DELETE,
        kind << KEY_SHIFT,
        atom,
        slot,
        value,
        0,
    )
}

/// The fields of a descriptor edit: the slot's attribute flags and accessor count.
fn descriptor_fields(slot: u32, attributes: crate::vm::ShapeAttributes) -> TransitionFields {
    let bits = u8::from(attributes.writable)
        | (u8::from(attributes.enumerable) * ENUMERABLE_FLAG)
        | (u8::from(attributes.configurable) * CONFIGURABLE_FLAG)
        | (u8::from(attributes.accessor) * ACCESSOR_FLAG);
    (
        transition_tag::DESCRIPTOR,
        bits,
        0,
        slot,
        0,
        attributes.accessors,
    )
}

/// Shape `shape` as its record: the parent, storage length, latest child and facts as the
/// table holds them, then the transition's tag, flags and operands. The memo and lookup index
/// are derived again after a restore.
pub(in crate::vm::snapshot) fn shape_record(shape: &Shape) -> [u8; SHAPE_RECORD] {
    let (tag, flags, atom, slot, value, extra) = transition_fields(shape);
    let mut record = [0; SHAPE_RECORD];
    record[RECORD_PARENT].copy_from_slice(&shape.parent.to_le_bytes());
    record[RECORD_STORAGE_LEN].copy_from_slice(&shape.storage_len.to_le_bytes());
    record[RECORD_LAST_CHILD].copy_from_slice(&shape.last_child.get().to_le_bytes());
    record[RECORD_FACTS].copy_from_slice(&shape.facts.0.to_le_bytes());
    record[RECORD_TAG] = tag;
    record[RECORD_FLAGS] = flags;
    record[RECORD_ATOM].copy_from_slice(&atom.to_le_bytes());
    record[RECORD_SLOT].copy_from_slice(&slot.to_le_bytes());
    record[RECORD_VALUE].copy_from_slice(&value.to_le_bytes());
    record[RECORD_EXTRA].copy_from_slice(&extra.to_le_bytes());
    record
}

/// The dictionary trigger a record's flag byte names.
fn dictionary_trigger_of_flags(flags: u8) -> SnapshotResult<DictionaryTrigger> {
    Ok(match flags {
        0 => DictionaryTrigger::PropertyCount,
        1 => DictionaryTrigger::DeletionPattern,
        DICTIONARY_PROTOTYPE_USE => DictionaryTrigger::PrototypeUse,
        DICTIONARY_MODULE_NAMESPACE => DictionaryTrigger::ModuleNamespace,
        _ => return Err(SnapshotError("invalid snapshot dictionary trigger".into())),
    })
}

/// The transition a tag names without operands.
fn bare_transition(tag: u8) -> Option<ShapeTransition> {
    Some(match tag {
        transition_tag::ROOT => ShapeTransition::Root,
        transition_tag::FUNCTION_NAME_RECONFIGURED => ShapeTransition::FunctionNameReconfigured,
        transition_tag::FUNCTION_LENGTH_RECONFIGURED => ShapeTransition::FunctionLengthReconfigured,
        transition_tag::VACANT => ShapeTransition::Vacant,
        _ => return None,
    })
}

/// The transition `shape_record` wrote, from its tag, flags and operands.
fn transition_of_fields(
    tag: u8,
    flags: u8,
    atom: u32,
    slot: u32,
    value: u64,
    extra: u32,
) -> SnapshotResult<ShapeTransition> {
    Ok(match tag {
        transition_tag::FUNCTION_NAME => ShapeTransition::FunctionName {
            name: Atom::from_raw(atom),
        },
        transition_tag::CONSTRUCTED => ShapeTransition::Constructed {
            constructor: Value::from_bits(value),
            new_target_is_base: flags & 1 != 0,
        },
        transition_tag::DICTIONARY => ShapeTransition::Dictionary {
            trigger: dictionary_trigger_of_flags(flags)?,
        },
        _ => transition_of_slot_fields(tag, flags, atom, slot, value, extra)?,
    })
}

/// The transition `shape_record` wrote for a key or attribute change, from its tag, flags and operands.
fn transition_of_slot_fields(
    tag: u8,
    flags: u8,
    atom: u32,
    slot: u32,
    value: u64,
    extra: u32,
) -> SnapshotResult<ShapeTransition> {
    let slot = quench_rows::SlotIndex::from_word(slot);
    Ok(match tag {
        transition_tag::ADD | transition_tag::ADD_ACCESSOR => ShapeTransition::Add {
            key: key_of_words(flags >> KEY_SHIFT, atom, value)?,
            slot,
            attributes: {
                let add = crate::vm::AddAttributes::from_bits(flags);
                if add.shape().accessor != (tag == transition_tag::ADD_ACCESSOR) {
                    return Err(SnapshotError("invalid add attributes".into()));
                }
                add
            },
        },
        transition_tag::DELETE => ShapeTransition::Delete {
            key: key_of_words(flags >> KEY_SHIFT, atom, value)?,
            slot,
        },
        transition_tag::DESCRIPTOR => ShapeTransition::Descriptor {
            slot,
            attributes: ShapeAttributes {
                writable: flags & WRITABLE_FLAG != 0,
                enumerable: flags & ENUMERABLE_FLAG != 0,
                configurable: flags & CONFIGURABLE_FLAG != 0,
                accessor: flags & ACCESSOR_FLAG != 0,
                accessors: extra,
            },
        },
        _ => bare_transition(tag)
            .ok_or_else(|| SnapshotError("invalid snapshot shape transition".into()))?,
    })
}

/// The shape `shape_record` wrote.
pub(in crate::vm::snapshot) fn shape_of_record(record: &[u8; SHAPE_RECORD]) -> SnapshotResult<Shape> {
    let word = |range: Range<usize>| u32::from_le_bytes(field_bytes(record, range.start));
    let flags = record[RECORD_FLAGS];
    let transition = transition_of_fields(
        record[RECORD_TAG],
        flags,
        word(RECORD_ATOM),
        word(RECORD_SLOT),
        u64::from_le_bytes(field_bytes(record, RECORD_VALUE.start)),
        word(RECORD_EXTRA),
    )?;
    let storage_len = word(RECORD_STORAGE_LEN);
    // Adds extend physical storage even when a prior delete left a hole.
    // Descriptors and deletes address slots already in that storage.
    let valid_slot = match transition {
        ShapeTransition::Add { slot, .. } => slot.word().checked_add(1) == Some(storage_len),
        ShapeTransition::Delete { slot, .. }
        | ShapeTransition::Descriptor { slot, .. } => slot.word() < storage_len,
        _ => true,
    };
    if !valid_slot {
        return Err(SnapshotError("invalid snapshot property slot for shape storage".into()));
    }
    Ok(Shape {
        parent: word(RECORD_PARENT),
        transition,
        storage_len,
        facts: ShapeFacts(u16::from_le_bytes(field_bytes(record, RECORD_FACTS.start))),
        memo: std::cell::Cell::new(ShapeMemo::INITIAL),
        lookup_index: std::cell::OnceCell::new(),
        last_child: std::cell::Cell::new(word(RECORD_LAST_CHILD)),
    })
}

#[test]
fn property_edits_require_a_slot_in_the_saved_layout() {
    for tag in [transition_tag::ADD, transition_tag::DELETE, transition_tag::DESCRIPTOR] {
        let mut record = [0; SHAPE_RECORD];
        record[RECORD_TAG] = tag;
        record[RECORD_FLAGS] = property_key_tag::STRING << KEY_SHIFT;
        record[RECORD_STORAGE_LEN].copy_from_slice(&2u32.to_le_bytes());
        record[RECORD_SLOT].copy_from_slice(&1u32.to_le_bytes());
        let shape = shape_of_record(&record).unwrap();
        assert_eq!(shape_record(&shape)[RECORD_SLOT], 1u32.to_le_bytes());
        record[RECORD_SLOT].copy_from_slice(&2u32.to_le_bytes());
        assert!(shape_of_record(&record).is_err());
        record[RECORD_SLOT].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(shape_of_record(&record).is_err(), tag == transition_tag::ADD);
    }
}
