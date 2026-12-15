//! Writes a cell: its tag, then the fields of its variant.

use super::*;
use crate::heap::BufferState;

fn write_view_length(writer: &mut Writer, length: ViewLength) {
    writer.bool(length.is_tracking());
    writer.u64(length.get().unwrap_or(0) as u64);
}

impl Cell {
    /// Writes this cell, or refuses one a snapshot cannot hold.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &impl ExtrasRead,
    ) -> SnapshotResult<()> {
        match self {
            Self::ArrayBuffer {
                object,
                bytes,
                state,
            } => write_array_buffer(writer, extras, object, bytes, *state),
            Self::TypedArray {
                object,
                buffer,
                length,
            } => write_typed_array(writer, extras, object, *buffer, *length),
            Self::DataView {
                object,
                buffer,
                length,
            } => write_data_view(writer, extras, object, *buffer, *length),
            Self::FinalizationRegistry {
                object,
                callback,
                entries,
            } => write_finalization_registry(writer, extras, object, *callback, entries),
            Self::RegExp { object, meta } => write_regexp(writer, extras, object, meta),
            Self::WasmTag {
                object,
                declarations,
                ty,
            } if crate::vm::js_tag_type() == (declarations.clone(), *ty) => {
                writer.u8(tag::JS_TAG);
                write_object(writer, extras, object)
            }
            _ => write_object_cell(self, writer, extras),
        }
    }
}

/// Writes the cells that hold objects and references to other values.
fn write_object_cell(
    cell: &Cell,
    writer: &mut Writer,
    extras: &impl ExtrasRead,
) -> SnapshotResult<()> {
    match cell {
        Cell::WeakMap { .. } | Cell::WeakSet { .. } | Cell::WeakRef { .. } => {
            write_weak_cell(cell, writer, extras)
        }
        Cell::Date {
            milliseconds,
            object,
        } => {
            writer.u8(tag::DATE);
            writer.f64(*milliseconds);
            write_object(writer, extras, object)
        }
        _ => write_linked_cell(cell, writer, extras),
    }
}

/// Writes the weak collections and the weak reference.
fn write_weak_cell(
    cell: &Cell,
    writer: &mut Writer,
    extras: &impl ExtrasRead,
) -> SnapshotResult<()> {
    match cell {
        Cell::WeakMap { object, entries } => {
            writer.u8(tag::WEAK_MAP);
            write_object(writer, extras, object)?;
            writer.len(entries.len());
            for (key, value) in entries.iter() {
                writer.value(*key);
                writer.value(*value);
            }
            Ok(())
        }
        Cell::WeakSet { object, entries } => {
            writer.u8(tag::WEAK_SET);
            write_object(writer, extras, object)?;
            writer.values(&entries.to_vec());
            Ok(())
        }
        Cell::WeakRef { object, target } => {
            writer.u8(tag::WEAK_REF);
            write_object(writer, extras, object)?;
            writer.option_value(target.map(|handle| handle.value));
            Ok(())
        }
        _ => write_value_cell(cell, writer),
    }
}

/// Writes the shadow realm and proxy cells, which hold references to other values.
fn write_linked_cell(
    cell: &Cell,
    writer: &mut Writer,
    extras: &impl ExtrasRead,
) -> SnapshotResult<()> {
    match cell {
        Cell::ShadowRealm {
            object,
            caller_global,
            realm_global,
        } => {
            writer.u8(tag::SHADOW_REALM);
            write_object(writer, extras, object)?;
            writer.value(*caller_global);
            writer.value(*realm_global);
            Ok(())
        }
        Cell::Proxy {
            object,
            kind,
            target,
            handler,
        } => {
            writer.u8(tag::PROXY);
            write_object(writer, extras, object)?;
            proxy_kind::write(writer, *kind);
            writer.value(*target);
            writer.value(*handler);
            Ok(())
        }
        _ => write_value_cell(cell, writer),
    }
}

/// Writes the cells that hold only plain values, or refuses them.
fn write_value_cell(cell: &Cell, writer: &mut Writer) -> SnapshotResult<()> {
    match cell {
        Cell::BindingReference {
            environment,
            slot,
            kind,
        } => {
            writer.u8(tag::BINDING_REFERENCE);
            writer.value(*environment);
            writer.u16(*slot);
            lexical_binding_kind::write(writer, *kind);
            Ok(())
        }
        Cell::BigInt(value) => {
            writer.u8(tag::BIGINT);
            writer.bytes(&value.to_num().to_signed_bytes_le());
            Ok(())
        }
        Cell::ExactInt64(value) => {
            writer.u8(tag::EXACT_INT64);
            writer.u64(*value as u64);
            Ok(())
        }
        Cell::Error(message) => {
            writer.u8(tag::ERROR);
            writer.str(message);
            Ok(())
        }
        _ => write_state_cell(cell, writer),
    }
}

/// Writes the promise-state and accessor-pair cells.
fn write_state_cell(cell: &Cell, writer: &mut Writer) -> SnapshotResult<()> {
    match cell {
        Cell::PromiseResolvingState {
            promise,
            already_resolved,
        } => {
            writer.u8(tag::PROMISE_RESOLVING_STATE);
            writer.value(*promise);
            writer.bool(*already_resolved);
            Ok(())
        }
        Cell::AccessorPair { getter, setter } => {
            writer.u8(tag::ACCESSOR_PAIR);
            writer.value(*getter);
            writer.value(*setter);
            Ok(())
        }
        _ => Err(unsupported_cell(cell)),
    }
}

/// The error a cell that a snapshot cannot hold reports: every variant not written above.
fn unsupported_cell(cell: &Cell) -> SnapshotError {
    SnapshotError::unsupported(match cell {
        Cell::ArrayFromAsyncState(_) | Cell::AwaitState(_) => "a suspended async operation",
        Cell::Coroutine(_) => "a coroutine",
        Cell::Promise(_) => "a promise outside its record space",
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

fn write_typed_array(
    writer: &mut Writer,
    extras: &impl ExtrasRead,
    object: &BufferViewObject,
    buffer: Value,
    length: ViewLength,
) -> SnapshotResult<()> {
    writer.u8(tag::TYPED_ARRAY);
    typed_array_kind::write(writer, object.native.kind());
    write_object(writer, extras, &object.object)?;
    writer.u64(object.offset as u64);
    writer.value(buffer);
    write_view_length(writer, length);
    Ok(())
}

fn write_data_view(
    writer: &mut Writer,
    extras: &impl ExtrasRead,
    object: &BufferViewObject,
    buffer: Value,
    length: ViewLength,
) -> SnapshotResult<()> {
    writer.u8(tag::DATA_VIEW);
    write_object(writer, extras, &object.object)?;
    writer.u64(object.offset as u64);
    writer.value(buffer);
    write_view_length(writer, length);
    Ok(())
}

fn write_array_buffer(
    writer: &mut Writer,
    extras: &impl ExtrasRead,
    object: &Object,
    bytes: &BufferBytes,
    state: BufferState,
) -> SnapshotResult<()> {
    let Some((contents, pinned_residue)) = bytes.snapshot_contents() else {
        return Err(SnapshotError::unsupported(
            "a buffer over Wasm or atomically shared memory",
        ));
    };
    writer.u8(tag::ARRAY_BUFFER);
    write_object(writer, extras, object)?;
    writer.bytes(contents);
    writer.bool(pinned_residue.is_some());
    writer.len(pinned_residue.unwrap_or_default());
    writer.bool(state.shared());
    writer.bool(state.detached());
    writer.u64(state.max_byte_length().unwrap_or_default() as u64);
    writer.bool(state.resizable());
    writer.bool(state.immutable());
    Ok(())
}

fn write_finalization_registry(
    writer: &mut Writer,
    extras: &impl ExtrasRead,
    object: &Object,
    callback: Value,
    entries: &FinalizationEntries,
) -> SnapshotResult<()> {
    writer.u8(tag::FINALIZATION_REGISTRY);
    write_object(writer, extras, object)?;
    writer.value(callback);
    writer.len(entries.len());
    for entry in entries.iter() {
        writer.value(entry.target.value);
        writer.value(entry.held);
        writer.option_value(entry.token.map(|handle| handle.value));
    }
    Ok(())
}

fn write_regexp(
    writer: &mut Writer,
    extras: &impl ExtrasRead,
    object: &Object,
    meta: &RegExpMeta,
) -> SnapshotResult<()> {
    writer.u8(tag::REGEXP);
    write_object(writer, extras, object)?;
    // The matcher is compiled again from the source and flags on restore.
    let RegExpMeta {
        source,
        flags,
        legacy_constructor,
        matcher: _,
    } = meta;
    source.write_snapshot(writer);
    writer.str(&flags.to_source_string());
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
