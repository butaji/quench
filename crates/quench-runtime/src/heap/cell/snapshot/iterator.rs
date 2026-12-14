//! Snapshot records of iterators and the helpers they run.

use super::*;

impl IteratorRecord {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &impl ExtrasRead,
    ) -> SnapshotResult<()> {
        let Self {
            object,
            source,
            index,
            done,
            ext,
            ..
        } = self;
        let IteratorExt {
            position_high,
            next_method,
            helper,
            helper_phase,
            generator,
        } = ext;
        // The helper state and generator record are in their slabs, written before the records:
        // the record writes their ids.
        write_object(writer, extras, object)?;
        writer.value(*source);
        iterator_kind::write(writer, self.kind());
        writer.u32(*index);
        writer.bool(*done);
        writer.u32(*position_high);
        writer.option_value(*next_method);
        helper_phase::write(writer, *helper_phase);
        writer.u32(*helper);
        writer.u32(*generator);
        Ok(())
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            object: read_object(reader)?,
            source: reader.value()?,
            kind: iterator_kind::read(reader)?.code(),
            index: reader.u32()?,
            done: reader.bool()?,
            ext: IteratorExt {
                position_high: reader.u32()?,
                next_method: reader.option_value()?,
                helper_phase: helper_phase::read(reader)?,
                helper: reader.u32()?,
                generator: reader.u32()?,
            },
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
            } => snap_regexp_string_match_all(writer, *input, *global, *unicode),
            Self::Map { callback, index } => {
                snap_callback_index(writer, helper_tag::MAP, *callback, *index)
            }
            Self::Filter { callback, index } => {
                snap_callback_index(writer, helper_tag::FILTER, *callback, *index)
            }
            Self::Take { remaining } => snap_remaining(writer, helper_tag::TAKE, *remaining),
            Self::Drop { remaining } => snap_remaining(writer, helper_tag::DROP, *remaining),
            Self::FlatMap {
                callback,
                index,
                inner,
            } => snap_flat_map(writer, *callback, *index, *inner),
            Self::Concat {
                items,
                methods,
                opened,
                next_item,
                active,
            } => snap_concat(writer, items, methods, opened, *next_item, *active),
            Self::Zip {
                iterators,
                padding,
                mode,
                keys,
                opened,
                done,
            } => snap_zip(writer, iterators, padding, *mode, keys, opened, *done),
        }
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
            helper_tag::CONCAT => unsnap_concat(reader)?,
            helper_tag::ZIP => unsnap_zip(reader)?,
            _ => return Err(SnapshotError("invalid snapshot iterator helper".into())),
        })
    }
}

/// A helper that holds a callback and the index it has reached: `map`, `filter`, `flatMap`.
fn snap_callback_index(
    writer: &mut Writer,
    code: u8,
    callback: Value,
    index: usize,
) -> SnapshotResult<()> {
    writer.u8(code);
    writer.value(callback);
    index.snap(writer)
}

fn snap_regexp_string_match_all(
    writer: &mut Writer,
    input: Value,
    global: bool,
    unicode: bool,
) -> SnapshotResult<()> {
    writer.u8(helper_tag::REGEXP_STRING_MATCH_ALL);
    writer.value(input);
    writer.bool(global);
    writer.bool(unicode);
    Ok(())
}

/// A `flatMap` helper: its callback and index, then the inner iterator it is draining.
fn snap_flat_map(
    writer: &mut Writer,
    callback: Value,
    index: usize,
    inner: Option<Value>,
) -> SnapshotResult<()> {
    snap_callback_index(writer, helper_tag::FLAT_MAP, callback, index)?;
    writer.option_value(inner);
    Ok(())
}

/// A helper that counts down what is left: `take` and `drop`.
fn snap_remaining(writer: &mut Writer, code: u8, remaining: f64) -> SnapshotResult<()> {
    writer.u8(code);
    writer.f64(remaining);
    Ok(())
}

fn snap_concat(
    writer: &mut Writer,
    items: &[Value],
    methods: &[Value],
    opened: &impl Snap,
    next_item: usize,
    active: Option<Value>,
) -> SnapshotResult<()> {
    writer.u8(helper_tag::CONCAT);
    writer.values(items);
    writer.values(methods);
    opened.snap(writer)?;
    next_item.snap(writer)?;
    writer.option_value(active);
    Ok(())
}

fn snap_zip(
    writer: &mut Writer,
    iterators: &[Value],
    padding: &[Value],
    mode: IteratorZipMode,
    keys: &impl Snap,
    opened: &impl Snap,
    done: bool,
) -> SnapshotResult<()> {
    writer.u8(helper_tag::ZIP);
    writer.values(iterators);
    writer.values(padding);
    mode.snap(writer)?;
    keys.snap(writer)?;
    opened.snap(writer)?;
    writer.bool(done);
    Ok(())
}

fn unsnap_concat(reader: &mut Reader<'_>) -> SnapshotResult<IteratorHelper> {
    Ok(IteratorHelper::Concat {
        items: reader.values()?,
        methods: reader.values()?,
        opened: Snap::unsnap(reader)?,
        next_item: Snap::unsnap(reader)?,
        active: reader.option_value()?,
    })
}

fn unsnap_zip(reader: &mut Reader<'_>) -> SnapshotResult<IteratorHelper> {
    Ok(IteratorHelper::Zip {
        iterators: reader.values()?,
        padding: reader.values()?,
        mode: Snap::unsnap(reader)?,
        keys: Snap::unsnap(reader)?,
        opened: Snap::unsnap(reader)?,
        done: reader.bool()?,
    })
}
