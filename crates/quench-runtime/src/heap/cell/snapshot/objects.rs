//! Snapshot records of arrays, plain objects, functions, symbols and collections.

use super::*;

impl ArrayObject {
    #[inline]
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let mut object = self.object.clone();
        if self.is_inline_elements() {
            let mut copy = self.clone();
            copy.materialize_inline_elements();
            object = copy.object.clone();
            write_object(writer, &object)?;
            writer.values(&copy.elements().values_cow());
            return Ok(());
        }
        write_object(writer, &object)?;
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
        let elements = crate::heap::ArrayElements::from(reader.values()?);
        Ok(Self::attach(object, elements))
    }
}

impl Object {
    #[inline]
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        write_object(writer, self)
    }

    #[inline]
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        read_object(reader)
    }
}

impl FunctionRecord {
    #[inline]
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self { object, env, kind } = self;
        // The creation realm, when overridden, is written with the object's extras.
        write_object(writer, object)?;
        writer.value(*env);
        kind.write_snapshot(writer);
        Ok(())
    }

    #[inline]
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            object: read_object(reader)?,
            env: reader.value()?,
            kind: FunctionKind::read_snapshot(reader)?,
        })
    }
}

impl SymbolData {
    #[inline]
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self { description, kind } = self;
        writer.option_str(description.as_deref());
        symbol_kind::write(writer, *kind);
        Ok(())
    }

    #[inline]
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        Ok(Self {
            description: reader.option_string()?.map(String::into_boxed_str),
            kind: symbol_kind::read(reader)?,
        })
    }
}

impl CollectionRecord {
    #[inline]
    pub(crate) fn write_snapshot(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.bool(matches!(self.entries, CollectionStorage::Map(_)));
        self.write_body(writer)
    }

    #[inline]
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
