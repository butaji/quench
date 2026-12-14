//! Writes a cell: its tag, then the fields of its variant.

use super::*;

fn write_view_length(writer: &mut Writer, length: ViewLength) {
    writer.bool(length.is_tracking());
    writer.u64(length.get().unwrap_or(0) as u64);
}

impl Cell {
    /// Writes this cell, or refuses one a snapshot cannot hold.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        match self {
            Self::ArrayBuffer { .. } | Self::TypedArray { .. } | Self::DataView { .. } => {
                write_buffer_cell(self, writer, extras, elements)
            }
            Self::WeakMap { .. }
            | Self::WeakSet { .. }
            | Self::WeakRef { .. }
            | Self::FinalizationRegistry { .. } => write_weak_cell(self, writer, extras, elements),
            Self::ShadowRealm { .. } | Self::Proxy { .. } | Self::BindingReference { .. } => {
                write_reference_cell(self, writer, extras, elements)
            }
            Self::BigInt(_)
            | Self::Date { .. }
            | Self::RegExp { .. }
            | Self::Error(_)
            | Self::Promise(_)
            | Self::PromiseResolvingState { .. }
            | Self::AccessorPair { .. } => write_value_cell(self, writer, extras, elements),
            Self::WasmTag {
                object,
                declarations,
                ty,
            } if crate::vm::js_tag_type() == (declarations.clone(), *ty) => {
                writer.u8(tag::JS_TAG);
                write_object(writer, extras, elements, object)
            }
            _ => Err(unsupported_cell(self)),
        }
    }
}

/// The error a cell that a snapshot cannot hold reports: every variant not written above.
fn unsupported_cell(cell: &Cell) -> SnapshotError {
    SnapshotError::unsupported(match cell {
        Cell::ArrayFromAsyncState(_) | Cell::AwaitState(_) => "a suspended async operation",
        Cell::Coroutine(_) => "a coroutine",
        Cell::TemporalDuration { .. }
        | Cell::TemporalPlainDate { .. }
        | Cell::TemporalPlainDateTime { .. }
        | Cell::TemporalPlainMonthDay { .. }
        | Cell::TemporalPlainYearMonth { .. }
        | Cell::TemporalZonedDateTime { .. }
        | Cell::TemporalInstant { .. } => "a Temporal object",
        _ => "WebAssembly",
    })
}

fn write_buffer_cell(cell: &Cell, writer: &mut Writer, extras: &ExtrasArena, elements: &ElementArena) -> SnapshotResult<()> {
    match cell {
        Cell::ArrayBuffer {
            object,
            bytes,
            shared,
            detached,
            max_byte_length,
            resizable,
            immutable,
        } => write_array_buffer(
            writer,
            extras,
            elements,
            object,
            bytes,
            *shared,
            *detached,
            *max_byte_length,
            *resizable,
            *immutable,
        ),
        Cell::TypedArray {
            object,
            buffer,
            length,
        } => write_typed_array(writer, extras, elements, object, *buffer, *length),
        Cell::DataView {
            object,
            buffer,
            length,
        } => write_data_view(writer, extras, elements, object, *buffer, *length),
        _ => unreachable!("the buffer group holds only array buffers and views"),
    }
}

fn write_typed_array(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &BufferViewObject,
    buffer: Value,
    length: ViewLength,
) -> SnapshotResult<()> {
    writer.u8(tag::TYPED_ARRAY);
    typed_array_kind::write(writer, object.native.kind());
    write_object(writer, extras, elements, &object.object)?;
    writer.u64(object.offset as u64);
    writer.value(buffer);
    write_view_length(writer, length);
    Ok(())
}

fn write_data_view(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &BufferViewObject,
    buffer: Value,
    length: ViewLength,
) -> SnapshotResult<()> {
    writer.u8(tag::DATA_VIEW);
    write_object(writer, extras, elements, &object.object)?;
    writer.u64(object.offset as u64);
    writer.value(buffer);
    write_view_length(writer, length);
    Ok(())
}

fn write_array_buffer(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &Object,
    bytes: &BufferBytes,
    shared: bool,
    detached: bool,
    max_byte_length: usize,
    resizable: bool,
    immutable: bool,
) -> SnapshotResult<()> {
    let Some((contents, pinned_residue)) = bytes.snapshot_contents() else {
        return Err(SnapshotError::unsupported(
            "a buffer over Wasm or atomically shared memory",
        ));
    };
    writer.u8(tag::ARRAY_BUFFER);
    write_object(writer, extras, elements, object)?;
    writer.bytes(contents);
    writer.bool(pinned_residue.is_some());
    writer.len(pinned_residue.unwrap_or_default());
    writer.bool(shared);
    writer.bool(detached);
    writer.u64(max_byte_length as u64);
    writer.bool(resizable);
    writer.bool(immutable);
    Ok(())
}

fn write_weak_cell(cell: &Cell, writer: &mut Writer, extras: &ExtrasArena, elements: &ElementArena) -> SnapshotResult<()> {
    match cell {
        Cell::WeakMap { object, entries } => {
            writer.u8(tag::WEAK_MAP);
            write_object(writer, extras, elements, object)?;
            writer.len(entries.len());
            for (key, value) in entries.iter() {
                writer.value(*key);
                writer.value(*value);
            }
        }
        Cell::WeakSet { object, entries } => {
            writer.u8(tag::WEAK_SET);
            write_object(writer, extras, elements, object)?;
            writer.values(&entries.to_vec());
        }
        Cell::WeakRef { object, target } => {
            writer.u8(tag::WEAK_REF);
            write_object(writer, extras, elements, object)?;
            writer.option_value(target.map(|handle| handle.value));
        }
        Cell::FinalizationRegistry {
            object,
            callback,
            entries,
        } => write_finalization_registry(writer, extras, elements, object, *callback, entries)?,
        _ => unreachable!("the weak group holds only weak collections and references"),
    }
    Ok(())
}

fn write_finalization_registry(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &Object,
    callback: Value,
    entries: &FinalizationEntries,
) -> SnapshotResult<()> {
    writer.u8(tag::FINALIZATION_REGISTRY);
    write_object(writer, extras, elements, object)?;
    writer.value(callback);
    writer.len(entries.len());
    for entry in entries.iter() {
        writer.value(entry.target.value);
        writer.value(entry.held);
        writer.option_value(entry.token.map(|handle| handle.value));
    }
    Ok(())
}

fn write_reference_cell(
    cell: &Cell,
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
) -> SnapshotResult<()> {
    match cell {
        Cell::ShadowRealm {
            object,
            caller_global,
            realm_global,
        } => {
            writer.u8(tag::SHADOW_REALM);
            write_object(writer, extras, elements, object)?;
            writer.value(*caller_global);
            writer.value(*realm_global);
        }
        Cell::Proxy {
            object,
            kind,
            target,
            handler,
        } => {
            writer.u8(tag::PROXY);
            write_object(writer, extras, elements, object)?;
            proxy_kind::write(writer, *kind);
            writer.value(*target);
            writer.value(*handler);
        }
        Cell::BindingReference {
            environment,
            slot,
            kind,
        } => {
            writer.u8(tag::BINDING_REFERENCE);
            writer.value(*environment);
            writer.u16(*slot);
            lexical_binding_kind::write(writer, *kind);
        }
        _ => unreachable!("the reference group holds only realm, proxy and binding cells"),
    }
    Ok(())
}

fn write_value_cell(cell: &Cell, writer: &mut Writer, extras: &ExtrasArena, elements: &ElementArena) -> SnapshotResult<()> {
    if write_scalar_value_cell(cell, writer) {
        return Ok(());
    }
    match cell {
        Cell::Date {
            milliseconds,
            object,
        } => {
            writer.u8(tag::DATE);
            writer.f64(*milliseconds);
            write_object(writer, extras, elements, object)?;
        }
        Cell::RegExp { object, meta } => write_regexp(writer, extras, elements, object, meta)?,
        Cell::Error(message) => {
            writer.u8(tag::ERROR);
            writer.str(message);
        }
        Cell::Promise(promise) => {
            writer.u8(tag::PROMISE);
            promise.write_snapshot(writer, extras, elements)?;
        }
        Cell::PromiseResolvingState {
            promise,
            already_resolved,
        } => {
            writer.u8(tag::PROMISE_RESOLVING_STATE);
            writer.value(*promise);
            writer.bool(*already_resolved);
        }
        Cell::AccessorPair { getter, setter } => {
            writer.u8(tag::ACCESSOR_PAIR);
            writer.value(*getter);
            writer.value(*setter);
        }
        _ => unreachable!("the value group holds only values, errors and promises"),
    }
    Ok(())
}

fn write_scalar_value_cell(cell: &Cell, writer: &mut Writer) -> bool {
    match cell {
        Cell::BigInt(value) => {
            writer.u8(tag::BIGINT);
            writer.bytes(&value.to_num().to_signed_bytes_le());
        }
        Cell::ExactInt64(value) => {
            writer.u8(tag::EXACT_INT64);
            writer.u64(*value as u64);
        }
        _ => return false,
    }
    true
}

fn write_regexp(
    writer: &mut Writer,
    extras: &ExtrasArena,
    elements: &ElementArena,
    object: &Object,
    meta: &RegExpMeta,
) -> SnapshotResult<()> {
    writer.u8(tag::REGEXP);
    write_object(writer, extras, elements, object)?;
    // The matcher is compiled again from the source and flags on restore.
    let RegExpMeta {
        source,
        flags,
        legacy_constructor,
        matcher: _,
    } = meta;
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
    Ok(())
}
