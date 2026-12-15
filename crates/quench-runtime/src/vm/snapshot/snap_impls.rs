//! How the VM's identity types are written to and read from a snapshot.
use super::*;
use crate::bytecode::{Atom, Register};
use quench_rows::{ShapeId, SlotIndex};
use std::ops::Range;

impl Snap for Native {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

impl Snap for WellKnownSymbols {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.0.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self(Snap::unsnap(reader)?))
    }
}

impl Snap for ShapeId {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.word());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_word(reader.u32()?))
    }
}

impl Snap for SlotIndex {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.word());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_word(reader.u32()?))
    }
}

impl Snap for ProgramId {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

impl Snap for Atom {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u32(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u32()?))
    }
}

impl Snap for Register {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.u16(self.raw());
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self::from_raw(reader.u16()?))
    }
}

impl Snap for JsString {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        self.write_snapshot(writer);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Self::read_snapshot(reader)
    }
}

/// `PropertyKey` tags, in declaration order.
mod property_key_tag {
    pub(super) const STRING: u8 = 0;
    pub(super) const SYMBOL: u8 = 1;
    pub(super) const PRIVATE: u8 = 2;
}

impl Snap for property_key::PropertyKey {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        match *self {
            Self::String(atom) => {
                writer.u8(property_key_tag::STRING);
                writer.u32(atom.raw());
            }
            Self::Symbol(symbol) => {
                writer.u8(property_key_tag::SYMBOL);
                writer.value(symbol);
            }
            Self::Private(home, atom) => {
                writer.u8(property_key_tag::PRIVATE);
                writer.value(home);
                writer.u32(atom.raw());
            }
        }
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            property_key_tag::STRING => Self::String(Atom::from_raw(reader.u32()?)),
            property_key_tag::SYMBOL => Self::Symbol(reader.value()?),
            property_key_tag::PRIVATE => {
                Self::Private(reader.value()?, Atom::from_raw(reader.u32()?))
            }
            _ => return Err(SnapshotError("invalid snapshot property key".into())),
        })
    }
}

crate::snapshot::snap_struct!(PropertyAttributes { [writable, enumerable, configurable, accessor]; getter, setter });
crate::snapshot::snap_struct!(ShapeAttributes { [writable, enumerable, configurable, accessor]; accessors });
crate::snapshot::snap_struct!(DataAttributes { [writable, enumerable, configurable]; });
crate::snapshot::snap_struct!(ArgumentsObjectTemplate {
    anchor,
    length_slot,
    callee_slot,
    iterator_slot
});
crate::snapshot::snap_struct!(IteratorRealmPrototypes {
    helper,
    wrapper,
    generator,
    async_generator
});
crate::snapshot::snap_struct!(ErrorRealmIntrinsics {
    host_formatter,
    constructor,
    stack_getter,
    stack_setter,
    call_site_constructor,
    call_site_prototype,
});
crate::snapshot::snap_struct!(PrivateHomeKey {
    environment,
    program,
    function,
    name
});
crate::snapshot::snap_struct!(RuntimeAtoms {
    lexical_this,
    new_target,
    regexp_exec,
    regexp_flags,
    last_index,
    regexp_flag_accessors,
    then,
    constructor,
    value_of,
    to_string,
    next,
    name,
    empty,
    value,
    done,
    iterator_return,
    writable,
    enumerable,
    configurable,
    get,
    set,
    bound_target,
    bound_this,
    bound_args,
    copy_within,
    proxy_traps,
});
crate::snapshot::snap_struct!(RealmIntrinsics {
    arguments_objects,
    iterator_prototypes,
    builtin_prototypes,
    function_constructors,
    promise_constructors,
    error_intrinsics,
    regexp_intrinsics,
    intl_number_format_constructors,
    intl_number_format_prototypes,
    intl_number_format_fallback_symbols,
    intl_collator_constructors,
    intl_collator_prototypes,
    intl_plural_rules_prototypes,
    intl_datetime_format_constructors,
    intl_datetime_format_prototypes,
    intl_datetime_format_fallback_symbols,
    intl_display_names_constructors,
    intl_display_names_prototypes,
    intl_duration_format_constructors,
    intl_duration_format_prototypes,
    intl_list_format_constructors,
    intl_list_format_prototypes,
    intl_relative_time_format_prototypes,
    intl_segmenter_prototypes,
    intl_segment_iterator_prototypes,
    intl_segments_prototypes,
    intl_locale_prototypes,
});

crate::snapshot::snapshot_enum!(dictionary_trigger: DictionaryTrigger {
    PropertyCount, DeletionPattern, PrototypeUse, ModuleNamespace,
});

impl Snap for DictionaryTrigger {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        dictionary_trigger::write(writer, *self);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        dictionary_trigger::read(reader)
    }
}

/// `ShapeTransition` tags, in declaration order.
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
}

/// The bytes of one shape's record in a snapshot (`shape_record`): fixed-width, so the table
/// reads back as one span with no per-field decoding.
pub(super) const SHAPE_RECORD: usize = 40;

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

/// The attribute flags of a shape record's flag byte (`data_bits`, `shape_record`).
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

fn data_bits(attributes: DataAttributes) -> u8 {
    u8::from(attributes.writable)
        | (u8::from(attributes.enumerable) * ENUMERABLE_FLAG)
        | (u8::from(attributes.configurable) * CONFIGURABLE_FLAG)
}

fn data_of_bits(bits: u8) -> DataAttributes {
    DataAttributes {
        writable: bits & WRITABLE_FLAG != 0,
        enumerable: bits & ENUMERABLE_FLAG != 0,
        configurable: bits & CONFIGURABLE_FLAG != 0,
    }
}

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
        } => add_fields(key, slot, attributes),
        ShapeTransition::Delete { key, slot } => delete_fields(key, slot),
        ShapeTransition::Vacant => (transition_tag::VACANT, 0, 0, 0, 0, 0),
        ShapeTransition::Descriptor { slot, attributes } => descriptor_fields(slot, attributes),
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

/// The fields of an added property: its key, slot and data attributes.
fn add_fields(
    key: property_key::PropertyKey,
    slot: u32,
    attributes: DataAttributes,
) -> TransitionFields {
    let (kind, atom, value) = key_words(key);
    (
        transition_tag::ADD,
        data_bits(attributes) | kind << KEY_SHIFT,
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
pub(super) fn shape_record(shape: &Shape) -> [u8; SHAPE_RECORD] {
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
    Ok(match tag {
        transition_tag::ADD => ShapeTransition::Add {
            key: key_of_words(flags >> KEY_SHIFT, atom, value)?,
            slot,
            attributes: data_of_bits(flags),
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
pub(super) fn shape_of_record(record: &[u8; SHAPE_RECORD]) -> SnapshotResult<Shape> {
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
    Ok(Shape {
        parent: word(RECORD_PARENT),
        transition,
        storage_len: word(RECORD_STORAGE_LEN),
        facts: ShapeFacts(u16::from_le_bytes(field_bytes(record, RECORD_FACTS.start))),
        memo: std::cell::Cell::new(ShapeMemo::INITIAL),
        lookup_index: std::cell::OnceCell::new(),
        last_child: std::cell::Cell::new(word(RECORD_LAST_CHILD)),
    })
}
