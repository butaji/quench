//! Reads a cell: its tag, then the fields of its variant.

use super::*;

fn read_view_length(reader: &mut Reader<'_>) -> SnapshotResult<ViewLength> {
    let (tracking, length) = (reader.bool()?, reader.u64()? as usize);
    Ok(ViewLength::new(length, tracking))
}

fn read_boxed_object(reader: &mut Reader<'_>) -> SnapshotResult<Box<Object>> {
    read_object(reader).map(Box::new)
}

impl Cell {
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        match reader.u8()? {
            tag::ARRAY_BUFFER => read_array_buffer(reader),
            tag::TYPED_ARRAY => read_typed_array(reader),
            tag::DATA_VIEW => read_data_view(reader),
            tag::WEAK_MAP => read_weak_map(reader),
            tag::WEAK_SET => read_weak_set(reader),
            tag::WEAK_REF => read_weak_ref(reader),
            kind => read_object_cell(reader, kind),
        }
    }
}

/// The object-backed cells that follow the buffer and collection cells.
fn read_object_cell(reader: &mut Reader<'_>, kind: u8) -> SnapshotResult<Cell> {
    match kind {
        tag::FINALIZATION_REGISTRY => read_finalization_registry(reader),
        tag::SHADOW_REALM => read_shadow_realm(reader),
        tag::PROXY => read_proxy(reader),
        tag::BINDING_REFERENCE => read_binding_reference(reader),
        tag::JS_TAG => Ok(crate::vm::js_tag_cell(read_boxed_object(reader)?)),
        tag::DATE => read_date(reader),
        tag::REGEXP => read_regexp(reader),
        kind => read_value_cell(reader, kind),
    }
}

/// The value cells: bigints, integers, errors, promise and accessor state.
fn read_value_cell(reader: &mut Reader<'_>, kind: u8) -> SnapshotResult<Cell> {
    match kind {
        tag::BIGINT => Ok(Cell::bigint(num_bigint::BigInt::from_signed_bytes_le(
            reader.bytes()?,
        ))),
        tag::EXACT_INT64 => Ok(Cell::ExactInt64(reader.u64()? as i64)),
        tag::ERROR => Ok(Cell::Error(reader.string()?)),
        tag::PROMISE_RESOLVING_STATE => Ok(Cell::PromiseResolvingState {
            promise: reader.value()?,
            already_resolved: reader.bool()?,
        }),
        tag::ACCESSOR_PAIR => Ok(Cell::AccessorPair {
            getter: reader.value()?,
            setter: reader.value()?,
        }),
        _ => Err(SnapshotError("invalid snapshot cell".into())),
    }
}

fn read_array_buffer(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::ArrayBuffer {
        object: read_boxed_object(reader)?,
        bytes: {
            let contents = reader.bytes()?.to_vec();
            let pinned = reader.bool()?;
            let residue = reader.len()?;
            crate::heap::BufferBytes::restored(contents, pinned.then_some(residue)).ok_or_else(
                || SnapshotError("snapshot buffer lost its observed alignment".into()),
            )?
        },
        state: {
            let shared = reader.bool()?;
            let detached = reader.bool()?;
            let max_byte_length = reader.u64()? as usize;
            let resizable = reader.bool()?;
            let immutable = reader.bool()?;
            crate::heap::BufferState::from_flags(
                shared,
                detached,
                resizable.then_some(max_byte_length),
                immutable,
            )
            .ok_or_else(|| SnapshotError("snapshot buffer has an impossible state".into()))?
        },
    })
}

fn read_typed_array(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    let kind = typed_array_kind::read(reader)?;
    Ok(Cell::TypedArray {
        object: Box::new(BufferViewObject {
            native: crate::heap::NativeView::typed(kind),
            object: read_object(reader)?,
            offset: reader.u64()? as usize,
        }),
        buffer: reader.value()?,
        length: read_view_length(reader)?,
    })
}

fn read_data_view(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::DataView {
        object: Box::new(BufferViewObject {
            native: Default::default(),
            object: read_object(reader)?,
            offset: reader.u64()? as usize,
        }),
        buffer: reader.value()?,
        length: read_view_length(reader)?,
    })
}

fn read_weak_map(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    let object = read_boxed_object(reader)?;
    let ordered = read_list(reader, |reader| Ok((reader.value()?, reader.value()?)))?;
    Ok(Cell::WeakMap {
        object,
        entries: Box::new(WeakMapEntries::from_entries(ordered)),
    })
}

fn read_weak_set(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::WeakSet {
        object: read_boxed_object(reader)?,
        entries: Box::new(WeakSetEntries::from_entries(reader.values()?)),
    })
}

fn read_weak_ref(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::WeakRef {
        object: read_boxed_object(reader)?,
        target: reader.option_value()?.map(|value| WeakHandle { value }),
    })
}

fn read_finalization_registry(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    let object = read_boxed_object(reader)?;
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
    Ok(Cell::FinalizationRegistry {
        object,
        callback,
        entries: Box::new(FinalizationEntries(entries)),
    })
}

fn read_shadow_realm(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::ShadowRealm {
        object: read_boxed_object(reader)?,
        caller_global: reader.value()?,
        realm_global: reader.value()?,
    })
}

fn read_proxy(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::Proxy {
        object: read_boxed_object(reader)?,
        kind: proxy_kind::read(reader)?,
        target: reader.value()?,
        handler: reader.value()?,
    })
}

fn read_binding_reference(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::BindingReference {
        environment: reader.value()?,
        slot: reader.u16()?,
        kind: lexical_binding_kind::read(reader)?,
    })
}

fn read_date(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    Ok(Cell::Date {
        milliseconds: reader.f64()?,
        object: read_boxed_object(reader)?,
    })
}

fn read_regexp(reader: &mut Reader<'_>) -> SnapshotResult<Cell> {
    let object = read_boxed_object(reader)?;
    let source = JsString::read_snapshot(reader)?;
    let flag_text = reader.string()?;
    let flags = crate::vm::RegExpFlags::parse(&flag_text)
        .map_err(|_| SnapshotError("invalid snapshot regexp flags".into()))?;
    let legacy_constructor = match reader.u8()? {
        0 => RegExpLegacyOwner::Enabled(reader.value()?),
        1 => RegExpLegacyOwner::Disabled(reader.value()?),
        _ => return Err(SnapshotError("invalid snapshot regexp owner".into())),
    };
    // A restored RegExp owns its record; literal sites share theirs again from the
    // program store (`ProgramStore::regexp_literal_meta`) on their next evaluation.
    Ok(Cell::RegExp {
        object: *object,
        meta: std::rc::Rc::new(RegExpMeta {
            source,
            flags,
            legacy_constructor,
            matcher: Default::default(),
        }),
    })
}
