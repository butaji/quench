//! Snapshot encoding of cells (`crate::snapshot`): each cell's Rust structure, field by field.
//! Values are written as their bits, every heap index being restored where it was.

mod cell_read;
mod cell_write;
mod environment;
mod extras;
pub(in crate::heap) use extras::{read_rare_table, write_rare_table};
mod iterator;
mod objects;
mod promise;
mod stack;
mod suspension;
use super::*;
use crate::snapshot::{
    Reader, Snap, SnapshotError, SnapshotResult, Writer, read_list, snap_struct, snapshot_enum,
};

snapshot_enum!(proxy_kind: ProxyKind { Object, Callable, Constructor });
macro_rules! typed_array_kind_snapshot {
    ($(($kind:ident, $native:ident, $name:literal, $width:literal)),* $(,)?) => {
        snapshot_enum!(typed_array_kind: TypedArrayKind { $($kind),* });
    };
}
for_each_typed_array!(typed_array_kind_snapshot);
snapshot_enum!(iterator_kind: IteratorKind {
    Array, ArrayKeys, ArrayValues, ArrayEntries, String, MapKeys, MapValues, MapEntries, SetValues,
    SetEntries, Protocol, RegExpStringMatchAll, IntlSegments, Map, Filter, Take, Drop, FlatMap, Concat,
    Zip, Generator, AsyncFromSync, AsyncGenerator,
});
snapshot_enum!(helper_phase: HelperPhase { Fresh, Running, Idle });
snapshot_enum!(prototype_lookup: PrototypeLookupState { Ordinary, Setup, Ready });
snapshot_enum!(structured_serialization: StructuredSerialization { Ordinary, Forbidden, TransferRequired });
snapshot_enum!(symbol_kind: SymbolKind { Public, HostPrivate });
snapshot_enum!(promise_state: crate::heap::PromiseState { Pending, Fulfilled, Rejected });
snapshot_enum!(promise_rejection: crate::heap::PromiseRejectionPhase {
    Unobserved, Observed, AwaitingReport, Reporting, Reported, HandledReported, Handled,
});
snapshot_enum!(lexical_binding_kind: crate::bytecode::LexicalBindingKind { Mutable, Immutable, FunctionName, PrivateName });

/// The stack data tag of a call-site record, the third `StackData` variant.
const STACK_DATA_CALL_SITE_TAG: u8 = 2;
/// The call-site name tag of an anonymous call site, the third `CallSiteName` variant.
const CALL_SITE_ANONYMOUS_TAG: u8 = 2;

/// The cell tags, in the order `Cell` declares its variants.
mod tag {
    pub(super) const ARRAY_BUFFER: u8 = 2;
    pub(super) const TYPED_ARRAY: u8 = 3;
    pub(super) const DATA_VIEW: u8 = 4;
    pub(super) const SHADOW_REALM: u8 = 7;
    pub(super) const WEAK_MAP: u8 = 8;
    pub(super) const WEAK_SET: u8 = 9;
    pub(super) const WEAK_REF: u8 = 10;
    pub(super) const FINALIZATION_REGISTRY: u8 = 11;
    pub(super) const PROXY: u8 = 13;
    pub(super) const BINDING_REFERENCE: u8 = 15;
    /// `WebAssembly.JSTag`, the one Wasm cell every realm holds (`wasm_js::js_tag_cell`).
    pub(super) const JS_TAG: u8 = 17;
    pub(super) const BIGINT: u8 = 18;
    pub(super) const DATE: u8 = 20;
    pub(super) const REGEXP: u8 = 21;
    pub(super) const ERROR: u8 = 22;
    pub(super) const PROMISE: u8 = 23;
    pub(super) const PROMISE_RESOLVING_STATE: u8 = 24;
    pub(super) const ACCESSOR_PAIR: u8 = 25;
    pub(super) const EXACT_INT64: u8 = 26;
}

impl Native {
    /// One past the last native's discriminant.
    pub const COUNT: u16 = Native::PrintError as u16 + 1;

    pub const fn from_discriminant(index: u16) -> Option<Self> {
        if index >= Self::COUNT {
            return None;
        }
        // SAFETY: Native is a fieldless repr(u16) enum with consecutive implicit
        // discriminants from zero to COUNT - 1.
        Some(unsafe { std::mem::transmute::<u16, Native>(index) })
    }

    pub(crate) fn write_snapshot(self, writer: &mut Writer) {
        writer.u16(self as u16);
    }

    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
    ) -> SnapshotResult<Self> {
        let index = reader.u16()?;
        Self::from_discriminant(index)
            .ok_or_else(|| SnapshotError("invalid snapshot native".into()))
    }
}

/// A function kind's tag in a snapshot.
const USER_FUNCTION: u8 = 0;
const NATIVE_FUNCTION: u8 = 1;

impl FunctionKind {
    pub(crate) fn write_snapshot(self, writer: &mut Writer) {
        match self {
            Self::User(program, function) => {
                writer.u8(USER_FUNCTION);
                writer.u32(program.raw());
                writer.u32(function);
            }
            Self::Native(native) => {
                writer.u8(NATIVE_FUNCTION);
                native.write_snapshot(writer);
            }
        }
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            USER_FUNCTION => Self::User(ProgramId::from_raw(reader.u32()?), reader.u32()?),
            NATIVE_FUNCTION => Self::Native(Native::read_snapshot(reader)?),
            _ => return Err(SnapshotError("invalid snapshot function kind".into())),
        })
    }
}

/// The tag a Latin-1 string takes in a snapshot (ASCII takes 0 and wide units 1).
const LATIN1_STRING_TAG: u8 = 2;

impl JsString {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) {
        match self.units() {
            crate::vm::wtf16::Units::Ascii(bytes) => {
                writer.u8(0);
                writer.bytes(bytes);
            }
            crate::vm::wtf16::Units::Latin1(bytes) => {
                writer.u8(LATIN1_STRING_TAG);
                writer.bytes(bytes);
            }
            crate::vm::wtf16::Units::Wide(units) => {
                writer.u8(1);
                writer.u16s(units);
            }
        }
    }

    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
    ) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            0 => {
                let bytes = reader.bytes()?;
                if !bytes.is_ascii() {
                    return Err(SnapshotError("invalid snapshot ASCII string".into()));
                }
                Self::from_unit_run(crate::vm::wtf16::Units::Ascii(bytes))
            }
            1 => Self::from_units(&reader.u16s()?),
            LATIN1_STRING_TAG => {
                Self::from_unit_run(crate::vm::wtf16::Units::Latin1(reader.bytes()?))
            }
            _ => return Err(SnapshotError("invalid snapshot string".into())),
        })
    }
}

fn write_object(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &Object,
) -> SnapshotResult<()> {
    writer.u32(object.meta());
    writer.u32(object.aux());
    match object.extras_id() {
        // The payload word: narrow inline values or the storage position.
        None => {
            writer.u8(0);
            // An array's word is its backing, which its record writes on its own.
            writer.u64(if object.is_array() {
                u64::from(super::EMPTY_POSITION)
            } else {
                object.payload
            });
        }
        // The payload word names the extras record, which the arena section holds: its id alone.
        Some(record) => {
            writer.u8(1);
            writer.u32(record.raw());
        }
    }
    writer.values(&object.elements(extras).values_cow(elements));
    Ok(())
}

/// An object and its elements, which an array's record attaches (`ArrayObject::attach`).
fn read_object_and_elements(
    reader: &mut Reader<'_>,
    arena: &mut ElementArena,
) -> SnapshotResult<(Object, crate::heap::ArrayElements)> {
    let meta = reader.u32()?;
    let auxiliary = reader.u32()?;
    let payload = match reader.u8()? {
        0 => reader.u64()?,
        1 => Object::tag_extras(
            crate::heap::side_arena::ArenaId::from_raw(reader.u32()?)
                .ok_or_else(|| SnapshotError("invalid snapshot object extras".into()))?,
        ),
        _ => return Err(SnapshotError("invalid snapshot object".into())),
    };
    let elements = crate::heap::ArrayElements::from_slice(arena, &reader.values()?);
    Ok((Object::from_header(meta, auxiliary, payload), elements))
}

/// An object that is no array, its elements in its extras.
fn read_object(reader: &mut Reader<'_>, extras: &mut ExtrasArena, arena: &mut ElementArena) -> SnapshotResult<Object> {
    let (mut object, elements) = read_object_and_elements(reader, arena)?;
    if !elements.is_empty(arena) {
        *object.elements_raw_mut_where(false, extras, arena) = elements;
    }
    Ok(object)
}

fn read_call_site(reader: &mut Reader<'_>) -> SnapshotResult<CallSiteRecord> {
    let location = match reader.u8()? {
        0 => CallSiteLocation::Source {
            file_name: reader.string()?,
            line: reader.u32()?,
            column: reader.u32()?,
        },
        1 => CallSiteLocation::Native,
        _ => return Err(SnapshotError("invalid snapshot call site".into())),
    };
    let name = match reader.u8()? {
        0 => CallSiteName::Callable(reader.value()?),
        1 => CallSiteName::Static(JsString::read_snapshot(reader)?),
        CALL_SITE_ANONYMOUS_TAG => CallSiteName::Anonymous,
        _ => return Err(SnapshotError("invalid snapshot call site name".into())),
    };
    Ok(CallSiteRecord {
        location,
        name,
        this_value: reader.value()?,
        hide_identity: reader.bool()?,
        is_constructor: reader.bool()?,
        eval_origin: if reader.bool()? {
            Some(JsString::read_snapshot(reader)?)
        } else {
            None
        },
    })
}

fn read_stack_data(reader: &mut Reader<'_>) -> SnapshotResult<StackData> {
    Ok(match reader.u8()? {
        0 => StackData::Captured {
            records: read_list(reader, read_call_site)?,
            source: if reader.bool()? {
                Some(crate::bytecode::ProgramSource::read_snapshot(reader)?)
            } else {
                None
            },
        },
        1 => StackData::Formatted(reader.value()?),
        STACK_DATA_CALL_SITE_TAG => StackData::CallSite(read_call_site(reader)?),
        _ => return Err(SnapshotError("invalid snapshot stack data".into())),
    })
}
