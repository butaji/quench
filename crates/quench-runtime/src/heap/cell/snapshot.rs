//! Snapshot encoding of cells (`crate::snapshot`): each cell's Rust structure, field by field.
//! Values are written as their bits, every heap index being restored where it was.

mod stack;
use super::*;
use crate::snapshot::{
    Reader, Snap, SnapshotError, SnapshotResult, Writer, read_list, snap_struct, snapshot_enum,
};
use stack::write_stack_data;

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

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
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

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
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

fn write_object(writer: &mut Writer, object: &Object) -> SnapshotResult<()> {
    writer.u32(object.meta());
    writer.u32(object.aux());
    match object.extras() {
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
        // The payload word is the extras pointer; the extras are written field by field.
        Some(extras) => {
            writer.u8(1);
            write_extras(writer, extras)?;
        }
    }
    Ok(())
}

fn read_object(reader: &mut Reader<'_>) -> SnapshotResult<Object> {
    let meta = reader.u32()?;
    let auxiliary = reader.u32()?;
    let payload = match reader.u8()? {
        0 => reader.u64()?,
        1 => Object::tag_extras(Box::new(read_extras(reader)?)),
        _ => return Err(SnapshotError("invalid snapshot object".into())),
    };
    Ok(Object::from_header(meta, auxiliary, payload))
}

fn write_extras(writer: &mut Writer, extras: &ObjectExtras) -> SnapshotResult<()> {
    let ObjectExtras {
        head:
            ObjectExtrasHead {
                inline_properties,
                arena_start,
                // An array's elements are written with its record (`ArrayObject::write_snapshot`).
                elements: _,
            },
        prototype_lookup: lookup,
        element_facts,
        // A restored heap gives each prototype a new watch (`Heap::register_restored_prototypes`).
        watch: _,
        rare,
    } = extras;
    let default_rare = RareExtras::default();
    let RareExtras {
        arguments_map,
        brand,
        external_address,
        boxed_primitive,
        function_realm,
        structured_serialization: serialization,
        structured_transfer_forbidden,
        module_bindings,
        deferred_module,
        stack_data,
        // Its code holds no global value; a restored heap runs no lane activation.
        global_values: _,
        window_depth: _,
    } = rare.as_deref().unwrap_or(&default_rare);
    if external_address.is_some() {
        return Err(SnapshotError::unsupported(
            "an object whose address an embedder observed",
        ));
    }
    prototype_lookup::write(writer, *lookup);
    writer.values(&inline_properties.0);
    writer.u32(*arena_start);
    writer.bool(arguments_map.is_some());
    if let Some(map) = arguments_map {
        writer.u16s(map);
    }
    writer.u8(*brand as u8);
    writer.bool(*structured_transfer_forbidden);
    writer.u8(element_facts.0);
    writer.option_value(*boxed_primitive);
    // Written only for a function of another realm than the main one.
    writer.bool(function_realm.is_some());
    if let Some(realm) = function_realm {
        writer.value(*realm);
    }
    structured_serialization::write(writer, *serialization);
    write_module_and_stack(writer, module_bindings, deferred_module, stack_data)
}

/// The module bindings, deferred module source and stack data, which end an object's extras.
fn write_module_and_stack(
    writer: &mut Writer,
    module_bindings: &[(Atom, ProgramId, u16)],
    deferred_module: &Option<crate::ModuleSource>,
    stack_data: &Option<StackData>,
) -> SnapshotResult<()> {
    writer.len(module_bindings.len());
    for (atom, program, slot) in module_bindings {
        writer.u32(*atom);
        writer.u32(program.raw());
        writer.u16(*slot);
    }
    writer.bool(deferred_module.is_some());
    if let Some(module) = deferred_module {
        write_module_source(writer, module);
    }
    writer.bool(stack_data.is_some());
    if let Some(stack) = stack_data {
        write_stack_data(writer, stack)?;
    }
    Ok(())
}

/// An object's element facts: a byte of known flags.
fn read_element_facts(reader: &mut Reader<'_>) -> SnapshotResult<ElementFacts> {
    let element_facts = reader.u8()?;
    if element_facts & !ElementFacts::ALL != 0 {
        return Err(SnapshotError("invalid snapshot element facts".into()));
    }
    Ok(ElementFacts(element_facts))
}

fn read_extras(reader: &mut Reader<'_>) -> SnapshotResult<ObjectExtras> {
    let prototype_lookup = prototype_lookup::read(reader)?;
    let inline = reader.values()?;
    let inline_properties = DisplacedInline(
        inline
            .try_into()
            .map_err(|_| SnapshotError("invalid snapshot inline properties".into()))?,
    );
    let arena_start = reader.u32()?;
    let arguments_map = if reader.bool()? {
        Some(reader.u16s()?)
    } else {
        None
    };
    let brand = ObjectBrand::from_u8(reader.u8()?)
        .ok_or_else(|| SnapshotError("invalid snapshot object brand".into()))?;
    let structured_transfer_forbidden = reader.bool()?;
    let element_facts = read_element_facts(reader)?;
    let boxed_primitive = reader.option_value()?;
    let function_realm = if reader.bool()? {
        Some(reader.value()?)
    } else {
        None
    };
    let structured_serialization = structured_serialization::read(reader)?;
    let module_bindings = read_list(reader, |reader| {
        Ok((
            reader.u32()?,
            ProgramId::from_raw(reader.u32()?),
            reader.u16()?,
        ))
    })?;
    let deferred_module = if reader.bool()? {
        Some(read_module_source(reader)?)
    } else {
        None
    };
    let stack_data = if reader.bool()? {
        Some(read_stack_data(reader)?)
    } else {
        None
    };
    let rare = RareExtras {
        arguments_map,
        brand,
        external_address: None,
        boxed_primitive,
        function_realm,
        structured_serialization,
        structured_transfer_forbidden,
        module_bindings,
        deferred_module,
        stack_data,
        global_values: None,
        window_depth: None,
    };
    let rare = Some(Box::new(rare));
    Ok(ObjectExtras {
        head: ObjectExtrasHead {
            inline_properties,
            arena_start,
            elements: Default::default(),
        },
        prototype_lookup,
        element_facts,
        watch: Default::default(),
        rare,
    })
}

fn write_view_length(writer: &mut Writer, length: ViewLength) {
    writer.bool(length.is_tracking());
    writer.u64(length.get().unwrap_or(0) as u64);
}

fn read_view_length(reader: &mut Reader<'_>) -> SnapshotResult<ViewLength> {
    let (tracking, length) = (reader.bool()?, reader.u64()? as usize);
    Ok(ViewLength::new(length, tracking))
}

fn write_module_source(writer: &mut Writer, module: &crate::ModuleSource) {
    writer.str(&module.name);
    writer.str(&module.source);
    writer.bool(module.typescript);
    writer.bool(module.original_bytes.is_some());
    if let Some(bytes) = &module.original_bytes {
        writer.bytes(bytes);
    }
}

fn read_module_source(reader: &mut Reader<'_>) -> SnapshotResult<crate::ModuleSource> {
    Ok(crate::ModuleSource {
        name: reader.string()?,
        source: reader.string()?.into(),
        typescript: reader.bool()?,
        original_bytes: if reader.bool()? {
            Some(reader.bytes()?.into())
        } else {
            None
        },
    })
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
        2 => CallSiteName::Anonymous,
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
        2 => StackData::CallSite(read_call_site(reader)?),
        _ => return Err(SnapshotError("invalid snapshot stack data".into())),
    })
}

impl ArrayObject {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        write_object(writer, &self.object)?;
        writer.values(&self.elements().values_cow());
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let object = read_object(reader)?;
        if !object.is_array() {
            return Err(SnapshotError(
                "snapshot array without its array flag".into(),
            ));
        }
        let elements = super::super::ArrayElements::from(reader.values()?);
        Ok(Self::attach(object, elements))
    }
}

impl Object {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        write_object(writer, self)
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        read_object(reader)
    }
}

impl FunctionRecord {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self { object, env, kind } = self;
        // The creation realm, when overridden, is written with the object's extras.
        write_object(writer, object)?;
        writer.value(*env);
        kind.write_snapshot(writer);
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            object: read_object(reader)?,
            env: reader.value()?,
            kind: FunctionKind::read_snapshot(reader)?,
        })
    }
}

impl SymbolData {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self { description, kind } = self;
        writer.option_str(description.as_deref());
        symbol_kind::write(writer, *kind);
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            description: reader.option_string()?.map(String::into_boxed_str),
            kind: symbol_kind::read(reader)?,
        })
    }
}

impl EnvironmentRecord {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            parent,
            function,
            slots,
            scope,
        } = self;
        writer.value(*parent);
        writer.u32(*function);
        writer.bool(slots.0.marked());
        writer.len(slots.0.len());
        for slot in slots.0.iter() {
            writer.value(slot.0);
        }
        scope.write_snapshot(writer);
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let parent = reader.value()?;
        let function = reader.u32()?;
        let marked = reader.bool()?;
        // Read straight into the record's own slice: no list of values copied over.
        let mut slots = crate::heap::ThinBoxSlice::from_exact_iter(
            reader
                .u64_iter()?
                .map(|bits| EnvironmentSlot(Value::from_bits(bits))),
        );
        if marked {
            slots.mark();
        }
        Ok(Self {
            parent,
            function,
            slots: EnvironmentSlots(slots),
            scope: EnvironmentScopeRef::read_snapshot(reader)?,
        })
    }
}

impl CollectionRecord {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.bool(matches!(self.entries, CollectionStorage::Map(_)));
        self.write_body(writer)
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let map = reader.bool()?;
        Self::read_body(reader, map)
    }

    /// The object and entries of a Map (`map`) or a Set, after its kind.
    fn write_body(&self, writer: &mut Writer) -> SnapshotResult<()> {
        write_object(writer, &self.object)?;
        match &self.entries {
            CollectionStorage::Map(entries) => {
                let (slots, hashes, live, iterators) = entries.snapshot_parts()?;
                writer.len(slots.len());
                for (key, value) in slots {
                    writer.value(*key);
                    writer.value(*value);
                }
                hashes.iter().for_each(|&hash| writer.u32(hash));
                writer.len(live);
                writer.values(iterators);
            }
            CollectionStorage::Set(entries) => {
                let (slots, hashes, live, iterators) = entries.snapshot_parts()?;
                writer.values(slots);
                hashes.iter().for_each(|&hash| writer.u32(hash));
                writer.len(live);
                writer.values(iterators);
            }
        }
        Ok(())
    }

    fn read_body(reader: &mut Reader<'_>, map: bool) -> SnapshotResult<Self> {
        let object = read_object(reader)?;
        let entries = if map {
            let slots = read_list(reader, |reader| Ok((reader.value()?, reader.value()?)))?;
            let hashes = (0..slots.len())
                .map(|_| reader.u32())
                .collect::<SnapshotResult<_>>()?;
            let (live, iterators) = (reader.len()?, reader.values()?);
            CollectionStorage::Map(
                crate::heap::CollectionEntries::from_snapshot_parts(slots, hashes, live, iterators)
                    .into(),
            )
        } else {
            let slots = reader.values()?;
            let hashes = (0..slots.len())
                .map(|_| reader.u32())
                .collect::<SnapshotResult<_>>()?;
            let (live, iterators) = (reader.len()?, reader.values()?);
            CollectionStorage::Set(
                crate::heap::CollectionEntries::from_snapshot_parts(slots, hashes, live, iterators)
                    .into(),
            )
        };
        Ok(Self { object, entries })
    }
}

impl IteratorRecord {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            object,
            source,
            kind,
            index,
            done,
            ext,
        } = self;
        let IteratorExt {
            position_high,
            next_method,
            helper,
            helper_phase,
            generator,
        } = ext;
        write_object(writer, object)?;
        writer.value(*source);
        iterator_kind::write(writer, *kind);
        writer.u32(*index);
        writer.bool(*done);
        writer.u32(*position_high);
        writer.option_value(*next_method);
        helper_phase::write(writer, *helper_phase);
        helper.snap(writer)?;
        generator.snap(writer)
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            object: read_object(reader)?,
            source: reader.value()?,
            kind: iterator_kind::read(reader)?,
            index: reader.u32()?,
            done: reader.bool()?,
            ext: IteratorExt {
                position_high: reader.u32()?,
                next_method: reader.option_value()?,
                helper_phase: helper_phase::read(reader)?,
                helper: Snap::unsnap(reader)?,
                generator: Snap::unsnap(reader)?,
            },
        })
    }
}

impl crate::heap::PromiseCell {
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let record = &self.record;
        let (state, result, rejection, host_context) = (
            record.state(),
            record.result(),
            record.rejection(),
            record.host_context(),
        );
        // A snapshot holds no module record (`PromiseRuntime::write_snapshot`), so no promise
        // is a module's evaluation promise.
        if record.module_evaluation {
            return Err(SnapshotError::unsupported("a module evaluation promise"));
        }
        write_object(writer, &self.object)?;
        promise_state::write(writer, state);
        writer.value(result);
        writer.len(record.reactions().count());
        for reaction in record.reactions() {
            writer.value(reaction.on_fulfilled);
            writer.value(reaction.on_rejected);
            writer.value(reaction.next);
            writer.bool(reaction.execution_context.get().is_some());
            if let Some(context) = reaction.execution_context.get() {
                writer.u64(context.0);
            }
        }
        let (phase, id) = rejection.parts();
        promise_rejection::write(writer, phase);
        writer.u64(id.map_or(0, std::num::NonZeroU64::get));
        writer.bool(host_context.get().is_some());
        if let Some(context) = host_context.get() {
            writer.u64(context.0);
        }
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let object = read_object(reader)?;
        let state = promise_state::read(reader)?;
        let result = reader.value()?;
        let reactions = read_list(reader, read_promise_reaction)?;
        let phase = promise_rejection::read(reader)?;
        let rejection = crate::heap::PromiseRejectionState::from_parts(
            phase,
            std::num::NonZeroU64::new(reader.u64()?),
        )
        .ok_or_else(|| SnapshotError("a reported promise rejection has no identifier".into()))?;
        let host_context = if reader.bool()? {
            Some(crate::HostExecutionContext(reader.u64()?))
        } else {
            None
        }
        .into();
        let record = crate::heap::PromiseRecord::from_parts(
            state,
            result,
            reactions.into(),
            rejection,
            host_context,
        )
        .ok_or_else(|| {
            SnapshotError("a promise's state contradicts its result or reactions".into())
        })?;
        Ok(Self { object, record })
    }
}

impl Cell {
    /// Writes this cell, or refuses one a snapshot cannot hold.
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        match self {
            Self::ArrayBuffer {
                object,
                bytes,
                shared,
                detached,
                max_byte_length,
                resizable,
                immutable,
            } => {
                let Some((contents, pinned_residue)) = bytes.snapshot_contents() else {
                    return Err(SnapshotError::unsupported(
                        "a buffer over Wasm or atomically shared memory",
                    ));
                };
                writer.u8(tag::ARRAY_BUFFER);
                write_object(writer, object)?;
                writer.bytes(contents);
                writer.bool(pinned_residue.is_some());
                writer.len(pinned_residue.unwrap_or_default());
                writer.bool(*shared);
                writer.bool(*detached);
                writer.u64(*max_byte_length as u64);
                writer.bool(*resizable);
                writer.bool(*immutable);
            }
            Self::TypedArray {
                object,
                buffer,
                length,
            } => {
                writer.u8(tag::TYPED_ARRAY);
                typed_array_kind::write(writer, object.native.kind());
                write_object(writer, &object.object)?;
                writer.u64(object.offset as u64);
                writer.value(*buffer);
                write_view_length(writer, *length);
            }
            Self::DataView {
                object,
                buffer,
                length,
            } => {
                writer.u8(tag::DATA_VIEW);
                write_object(writer, &object.object)?;
                writer.u64(object.offset as u64);
                writer.value(*buffer);
                write_view_length(writer, *length);
            }
            Self::ShadowRealm {
                object,
                caller_global,
                realm_global,
            } => {
                writer.u8(tag::SHADOW_REALM);
                write_object(writer, object)?;
                writer.value(*caller_global);
                writer.value(*realm_global);
            }
            Self::WeakMap { object, entries } => {
                writer.u8(tag::WEAK_MAP);
                write_object(writer, object)?;
                writer.len(entries.len());
                for (key, value) in entries.iter() {
                    writer.value(*key);
                    writer.value(*value);
                }
            }
            Self::WeakSet { object, entries } => {
                writer.u8(tag::WEAK_SET);
                write_object(writer, object)?;
                writer.values(&entries.to_vec());
            }
            Self::WeakRef { object, target } => {
                writer.u8(tag::WEAK_REF);
                write_object(writer, object)?;
                writer.option_value(target.map(|handle| handle.value));
            }
            Self::FinalizationRegistry {
                object,
                callback,
                entries,
            } => {
                writer.u8(tag::FINALIZATION_REGISTRY);
                write_object(writer, object)?;
                writer.value(*callback);
                writer.len(entries.len());
                for entry in entries.iter() {
                    writer.value(entry.target.value);
                    writer.value(entry.held);
                    writer.option_value(entry.token.map(|handle| handle.value));
                }
            }
            Self::Proxy {
                object,
                kind,
                target,
                handler,
            } => {
                writer.u8(tag::PROXY);
                write_object(writer, object)?;
                proxy_kind::write(writer, *kind);
                writer.value(*target);
                writer.value(*handler);
            }
            Self::BindingReference {
                environment,
                slot,
                kind,
            } => {
                writer.u8(tag::BINDING_REFERENCE);
                writer.value(*environment);
                writer.u16(*slot);
                lexical_binding_kind::write(writer, *kind);
            }
            Self::BigInt(value) => {
                writer.u8(tag::BIGINT);
                writer.bytes(&value.to_num().to_signed_bytes_le());
            }
            Self::Date {
                milliseconds,
                object,
            } => {
                writer.u8(tag::DATE);
                writer.f64(*milliseconds);
                write_object(writer, object)?;
            }
            Self::RegExp { object, meta } => {
                writer.u8(tag::REGEXP);
                write_object(writer, object)?;
                // The matcher is compiled again from the source and flags on restore.
                let RegExpMeta {
                    source,
                    flags,
                    legacy_constructor,
                    matcher: _,
                } = &**meta;
                source.write_snapshot(writer);
                writer.str(&flags.text());
                match legacy_constructor {
                    RegExpLegacyOwner::Enabled(value) => {
                        writer.u8(0);
                        writer.value(*value);
                    }
                    RegExpLegacyOwner::Disabled(value) => {
                        writer.u8(1);
                        writer.value(*value);
                    }
                }
            }
            Self::Error(message) => {
                writer.u8(tag::ERROR);
                writer.str(message);
            }
            Self::Promise(promise) => {
                writer.u8(tag::PROMISE);
                promise.write_snapshot(writer)?;
            }
            Self::PromiseResolvingState {
                promise,
                already_resolved,
            } => {
                writer.u8(tag::PROMISE_RESOLVING_STATE);
                writer.value(*promise);
                writer.bool(*already_resolved);
            }
            Self::AccessorPair { getter, setter } => {
                writer.u8(tag::ACCESSOR_PAIR);
                writer.value(*getter);
                writer.value(*setter);
            }
            Self::ArrayFromAsyncState(_) | Self::AwaitState(_) => {
                return Err(SnapshotError::unsupported("a suspended async operation"));
            }
            Self::WasmTag {
                object,
                declarations,
                ty,
            } if crate::vm::js_tag_type() == (declarations.clone(), *ty) => {
                writer.u8(tag::JS_TAG);
                write_object(writer, object)?;
            }
            Self::WasmBits64(_)
            | Self::WasmInstance(_)
            | Self::WasmV128(_)
            | Self::WasmExtern(_)
            | Self::WasmException { .. }
            | Self::WasmTag { .. }
            | Self::WasmHostFunction { .. }
            | Self::WasmElements(_)
            | Self::WasmObject { .. }
            | Self::WasmGlobal { .. }
            | Self::WasmMemory { .. }
            | Self::WasmTable { .. } => return Err(SnapshotError::unsupported("WebAssembly")),
            Self::TemporalDuration { .. }
            | Self::TemporalPlainDate { .. }
            | Self::TemporalPlainDateTime { .. }
            | Self::TemporalPlainMonthDay { .. }
            | Self::TemporalPlainYearMonth { .. }
            | Self::TemporalZonedDateTime { .. }
            | Self::TemporalInstant { .. } => {
                return Err(SnapshotError::unsupported("a Temporal object"));
            }
        }
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let boxed_object = |reader: &mut Reader<'_>| read_object(reader).map(Box::new);
        Ok(match reader.u8()? {
            tag::ARRAY_BUFFER => Self::ArrayBuffer {
                object: boxed_object(reader)?,
                bytes: {
                    let contents = reader.bytes()?.to_vec();
                    let pinned = reader.bool()?;
                    let residue = reader.len()?;
                    crate::heap::BufferBytes::restored(contents, pinned.then_some(residue))
                        .ok_or_else(|| {
                            SnapshotError("snapshot buffer lost its observed alignment".into())
                        })?
                },
                shared: reader.bool()?,
                detached: reader.bool()?,
                max_byte_length: reader.u64()? as usize,
                resizable: reader.bool()?,
                immutable: reader.bool()?,
            },
            tag::TYPED_ARRAY => {
                let kind = typed_array_kind::read(reader)?;
                Self::TypedArray {
                    object: Box::new(BufferViewObject {
                        native: crate::heap::NativeView::typed(kind),
                        object: read_object(reader)?,
                        offset: reader.u64()? as usize,
                    }),
                    buffer: reader.value()?,
                    length: read_view_length(reader)?,
                }
            }
            tag::DATA_VIEW => Self::DataView {
                object: Box::new(BufferViewObject {
                    native: Default::default(),
                    object: read_object(reader)?,
                    offset: reader.u64()? as usize,
                }),
                buffer: reader.value()?,
                length: read_view_length(reader)?,
            },
            tag::SHADOW_REALM => Self::ShadowRealm {
                object: boxed_object(reader)?,
                caller_global: reader.value()?,
                realm_global: reader.value()?,
            },
            tag::WEAK_MAP => {
                let object = boxed_object(reader)?;
                let ordered = read_list(reader, |reader| Ok((reader.value()?, reader.value()?)))?;
                Self::WeakMap {
                    object,
                    entries: Box::new(WeakMapEntries::from_entries(ordered)),
                }
            }
            tag::WEAK_SET => Self::WeakSet {
                object: boxed_object(reader)?,
                entries: Box::new(WeakSetEntries::from_entries(reader.values()?)),
            },
            tag::WEAK_REF => Self::WeakRef {
                object: boxed_object(reader)?,
                target: reader.option_value()?.map(|value| WeakHandle { value }),
            },
            tag::FINALIZATION_REGISTRY => {
                let object = boxed_object(reader)?;
                let callback = reader.value()?;
                let entries = read_list(reader, |reader| {
                    Ok(FinalizationEntry {
                        target: WeakHandle {
                            value: reader.value()?,
                        },
                        held: reader.value()?,
                        token: reader.option_value()?.map(|value| WeakHandle { value }),
                    })
                })?;
                Self::FinalizationRegistry {
                    object,
                    callback,
                    entries: Box::new(FinalizationEntries(entries)),
                }
            }
            tag::PROXY => Self::Proxy {
                object: boxed_object(reader)?,
                kind: proxy_kind::read(reader)?,
                target: reader.value()?,
                handler: reader.value()?,
            },
            tag::BINDING_REFERENCE => Self::BindingReference {
                environment: reader.value()?,
                slot: reader.u16()?,
                kind: lexical_binding_kind::read(reader)?,
            },
            tag::JS_TAG => crate::vm::js_tag_cell(boxed_object(reader)?),
            tag::BIGINT => Self::bigint(num_bigint::BigInt::from_signed_bytes_le(reader.bytes()?)),
            tag::DATE => Self::Date {
                milliseconds: reader.f64()?,
                object: boxed_object(reader)?,
            },
            tag::REGEXP => {
                let object = boxed_object(reader)?;
                let source = JsString::read_snapshot(reader)?;
                let flag_text = reader.string()?;
                let flags = crate::vm::RegExpFlags::of(&flag_text)
                    .ok_or_else(|| SnapshotError("invalid snapshot regexp flags".into()))?;
                let legacy_constructor = match reader.u8()? {
                    0 => RegExpLegacyOwner::Enabled(reader.value()?),
                    1 => RegExpLegacyOwner::Disabled(reader.value()?),
                    _ => return Err(SnapshotError("invalid snapshot regexp owner".into())),
                };
                // A restored RegExp owns its record; literal sites share theirs again from the
                // program store (`ProgramStore::regexp_literal_meta`) on their next evaluation.
                Self::RegExp {
                    object: *object,
                    meta: std::rc::Rc::new(RegExpMeta {
                        source,
                        flags,
                        legacy_constructor,
                        matcher: Default::default(),
                    }),
                }
            }
            tag::ERROR => Self::Error(reader.string()?),
            tag::PROMISE => {
                Self::Promise(Box::new(crate::heap::PromiseCell::read_snapshot(reader)?))
            }
            tag::PROMISE_RESOLVING_STATE => Self::PromiseResolvingState {
                promise: reader.value()?,
                already_resolved: reader.bool()?,
            },
            tag::ACCESSOR_PAIR => Self::AccessorPair {
                getter: reader.value()?,
                setter: reader.value()?,
            },
            _ => return Err(SnapshotError("invalid snapshot cell".into())),
        })
    }
}

impl EnvironmentScopeRef {
    fn write_snapshot(&self, writer: &mut Writer) {
        match self.scope() {
            None => {
                writer.u8(0);
                writer.bool(self.program().is_some());
                writer.u32(self.program().unwrap_or(0));
            }
            Some(EnvironmentScope {
                program,
                root_eval_scope,
                binding_site_pc,
                dynamic_bindings,
                with_objects,
            }) => {
                writer.u8(1);
                writer.bool(program.is_some());
                writer.u32(program.unwrap_or(0));
                writer.bool(*root_eval_scope);
                writer.bool(binding_site_pc.is_some());
                writer.u32(binding_site_pc.unwrap_or(0));
                match dynamic_bindings {
                    EnvironmentBindings::Owned(bindings) => {
                        writer.u8(0);
                        writer.len(bindings.len());
                        for (atom, value) in bindings {
                            writer.u32(*atom);
                            writer.value(*value);
                        }
                    }
                    EnvironmentBindings::Shared(value) => {
                        writer.u8(1);
                        writer.value(*value);
                    }
                }
                writer.values(with_objects);
            }
        }
    }

    fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let has_program = reader.bool()?;
        let program = reader.u32()?;
        let program = has_program.then_some(program);
        match tag {
            0 => Self::inline(program)
                .ok_or_else(|| SnapshotError("invalid snapshot inline scope".into())),
            1 => {
                let root_eval_scope = reader.bool()?;
                let has_pc = reader.bool()?;
                let pc = reader.u32()?;
                let dynamic_bindings = match reader.u8()? {
                    0 => EnvironmentBindings::Owned(read_list(reader, |reader| {
                        Ok((reader.u32()?, reader.value()?))
                    })?),
                    1 => EnvironmentBindings::Shared(reader.value()?),
                    _ => return Err(SnapshotError("invalid snapshot scope bindings".into())),
                };
                let with_objects = reader.values()?.into_boxed_slice();
                Ok(Self::boxed(EnvironmentScope {
                    program,
                    root_eval_scope,
                    binding_site_pc: has_pc.then_some(pc),
                    dynamic_bindings,
                    with_objects,
                }))
            }
            _ => Err(SnapshotError("invalid snapshot scope".into())),
        }
    }
}

// A suspended generator or iterator helper: its saved activation is plain data, whose program
// counter names the same instruction of the same function record once restored.
use crate::vm::activation::{
    AsyncGeneratorOperation, AsyncGeneratorRequest, CallContext, Completion,
};

snapshot_enum!(async_generator_operation: AsyncGeneratorOperation { Next, Return, Throw });
snapshot_enum!(iterator_zip_mode: IteratorZipMode { Shortest, Longest, Strict });

macro_rules! snap_via_enum {
    ($($ty:ty => $module:ident;)*) => {$(
        impl Snap for $ty {
            fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
                $module::write(writer, *self);
                Ok(())
            }
            fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
                $module::read(reader)
            }
        }
    )*};
}
snap_via_enum! {
    AsyncGeneratorOperation => async_generator_operation;
    IteratorZipMode => iterator_zip_mode;
}

snap_struct!(AsyncGeneratorRequest {
    operation,
    promise,
    value
});
snap_struct!(crate::vm::ActiveIterator { iterator, done });

/// `CallContext` tags, in declaration order.
mod call_context_tag {
    pub(super) const FUNCTION: u8 = 0;
    pub(super) const DIRECT_EVAL: u8 = 1;
    pub(super) const INDIRECT_EVAL: u8 = 2;
    pub(super) const INTERNAL: u8 = 3;
    pub(super) const CONSTRUCTOR: u8 = 4;
}

impl Snap for CallContext {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (tag, value) = match *self {
            Self::Function(value) => (call_context_tag::FUNCTION, value),
            Self::DirectEval(value) => (call_context_tag::DIRECT_EVAL, value),
            Self::IndirectEval(value) => (call_context_tag::INDIRECT_EVAL, value),
            Self::Internal => (call_context_tag::INTERNAL, Value::UNDEFINED),
            Self::Constructor(value) => (call_context_tag::CONSTRUCTOR, value),
        };
        writer.u8(tag);
        writer.value(value);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let value = reader.value()?;
        Ok(match tag {
            call_context_tag::FUNCTION => Self::Function(value),
            call_context_tag::DIRECT_EVAL => Self::DirectEval(value),
            call_context_tag::INDIRECT_EVAL => Self::IndirectEval(value),
            call_context_tag::INTERNAL => Self::Internal,
            call_context_tag::CONSTRUCTOR => Self::Constructor(value),
            _ => return Err(SnapshotError("invalid snapshot call context".into())),
        })
    }
}

/// `Completion` tags, in declaration order. 2 was a thrown resume's, which no suspension
/// records (a throw enters the frame's error boundary at once); snapshots keep the numbers.
mod completion_tag {
    pub(super) const GENERATOR_START: u8 = 0;
    pub(super) const RETURN: u8 = 1;
    pub(super) const YIELD: u8 = 3;
    pub(super) const AWAIT: u8 = 4;
}

impl Snap for Completion {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (tag, value) = match *self {
            Self::GeneratorStart => (completion_tag::GENERATOR_START, Value::UNDEFINED),
            Self::Return(value) => (completion_tag::RETURN, value),
            Self::Yield(value) => (completion_tag::YIELD, value),
            Self::Await(value) => (completion_tag::AWAIT, value),
        };
        writer.u8(tag);
        writer.value(value);
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let tag = reader.u8()?;
        let value = reader.value()?;
        Ok(match tag {
            completion_tag::GENERATOR_START => Self::GeneratorStart,
            completion_tag::RETURN => Self::Return(value),
            completion_tag::YIELD => Self::Yield(value),
            completion_tag::AWAIT => Self::Await(value),
            _ => return Err(SnapshotError("invalid snapshot completion".into())),
        })
    }
}

/// `IteratorHelper` tags, in declaration order.
mod helper_tag {
    pub(super) const REGEXP_STRING_MATCH_ALL: u8 = 0;
    pub(super) const MAP: u8 = 1;
    pub(super) const FILTER: u8 = 2;
    pub(super) const TAKE: u8 = 3;
    pub(super) const DROP: u8 = 4;
    pub(super) const FLAT_MAP: u8 = 5;
    pub(super) const CONCAT: u8 = 6;
    pub(super) const ZIP: u8 = 7;
}

impl Snap for IteratorHelper {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        match self {
            Self::RegExpStringMatchAll {
                input,
                global,
                unicode,
            } => {
                writer.u8(helper_tag::REGEXP_STRING_MATCH_ALL);
                writer.value(*input);
                writer.bool(*global);
                writer.bool(*unicode);
            }
            Self::Map { callback, index } => {
                writer.u8(helper_tag::MAP);
                writer.value(*callback);
                index.snap(writer)?;
            }
            Self::Filter { callback, index } => {
                writer.u8(helper_tag::FILTER);
                writer.value(*callback);
                index.snap(writer)?;
            }
            Self::Take { remaining } => {
                writer.u8(helper_tag::TAKE);
                writer.f64(*remaining);
            }
            Self::Drop { remaining } => {
                writer.u8(helper_tag::DROP);
                writer.f64(*remaining);
            }
            Self::FlatMap {
                callback,
                index,
                inner,
            } => {
                writer.u8(helper_tag::FLAT_MAP);
                writer.value(*callback);
                index.snap(writer)?;
                writer.option_value(*inner);
            }
            Self::Concat {
                items,
                methods,
                opened,
                next_item,
                active,
            } => {
                writer.u8(helper_tag::CONCAT);
                writer.values(items);
                writer.values(methods);
                opened.snap(writer)?;
                next_item.snap(writer)?;
                writer.option_value(*active);
            }
            Self::Zip {
                iterators,
                padding,
                mode,
                keys,
                opened,
                done,
            } => {
                writer.u8(helper_tag::ZIP);
                writer.values(iterators);
                writer.values(padding);
                mode.snap(writer)?;
                keys.snap(writer)?;
                opened.snap(writer)?;
                writer.bool(*done);
            }
        }
        Ok(())
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(match reader.u8()? {
            helper_tag::REGEXP_STRING_MATCH_ALL => Self::RegExpStringMatchAll {
                input: reader.value()?,
                global: reader.bool()?,
                unicode: reader.bool()?,
            },
            helper_tag::MAP => Self::Map {
                callback: reader.value()?,
                index: Snap::unsnap(reader)?,
            },
            helper_tag::FILTER => Self::Filter {
                callback: reader.value()?,
                index: Snap::unsnap(reader)?,
            },
            helper_tag::TAKE => Self::Take {
                remaining: reader.f64()?,
            },
            helper_tag::DROP => Self::Drop {
                remaining: reader.f64()?,
            },
            helper_tag::FLAT_MAP => Self::FlatMap {
                callback: reader.value()?,
                index: Snap::unsnap(reader)?,
                inner: reader.option_value()?,
            },
            helper_tag::CONCAT => Self::Concat {
                items: reader.values()?,
                methods: reader.values()?,
                opened: Snap::unsnap(reader)?,
                next_item: Snap::unsnap(reader)?,
                active: reader.option_value()?,
            },
            helper_tag::ZIP => Self::Zip {
                iterators: reader.values()?,
                padding: reader.values()?,
                mode: Snap::unsnap(reader)?,
                keys: Snap::unsnap(reader)?,
                opened: Snap::unsnap(reader)?,
                done: reader.bool()?,
            },
            _ => return Err(SnapshotError("invalid snapshot iterator helper".into())),
        })
    }
}

/// One reaction of a snapshotted promise: its two handlers, its chained promise and its host context.
fn read_promise_reaction(reader: &mut Reader<'_>) -> SnapshotResult<crate::heap::PromiseReaction> {
    Ok(crate::heap::PromiseReaction {
        on_fulfilled: reader.value()?,
        on_rejected: reader.value()?,
        next: reader.value()?,
        execution_context: if reader.bool()? {
            Some(crate::HostExecutionContext(reader.u64()?))
        } else {
            None
        }
        .into(),
    })
}
