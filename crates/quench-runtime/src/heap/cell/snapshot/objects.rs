//! Snapshot records of arrays, plain objects, functions, symbols and collections.

use super::*;
use crate::heap::{ArenaEntries, RECORD_WORDS};

impl ArrayObject {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
    ) -> SnapshotResult<()> {
        if self.is_inline_elements() {
            let mut copy = self.clone();
            copy.materialize_inline_elements();
            return write_object(writer, extras, &copy.object);
        }
        write_object(writer, extras, &self.object)
    }

    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let (object, elements) = read_object_and_elements(reader)?;
        if !object.is_array() {
            return Err(SnapshotError(
                "snapshot array without its array flag".into(),
            ));
        }
        Ok(Self::attach(object, elements))
    }
}

impl Object {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
    ) -> SnapshotResult<()> {
        write_object(writer, extras, self)
    }

    #[inline]
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        read_object(reader)
    }
}

impl FunctionRecord {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
    ) -> SnapshotResult<()> {
        let Self { object, env, kind } = self;
        // The creation realm, when overridden, is written with the object's extras.
        write_object(writer, extras, object)?;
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
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
    ) -> SnapshotResult<()> {
        writer.bool(matches!(self.entries, CollectionStorage::Map(_)));
        self.write_body(writer, extras)
    }

    #[inline]
    pub(crate) fn read_snapshot(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let map = reader.bool()?;
        Self::read_body(reader, map)
    }

    /// The object of a Map or a Set, then its entries record: the runs stay in the collection
    /// arenas, which a snapshot maps verbatim, so the record's words are all that is written.
    fn write_body(&self, writer: &mut Writer, extras: &ExtrasArena) -> SnapshotResult<()> {
        write_object(writer, extras, &self.object)?;
        let entries = self.entries.record();
        if entries.is_walked() {
            return Err(SnapshotError::unsupported("a collection being walked"));
        }
        entries
            .words()
            .into_iter()
            .for_each(|word| writer.u32(word));
        Ok(())
    }

    fn read_body(reader: &mut Reader<'_>, map: bool) -> SnapshotResult<Self> {
        let object = read_object(reader)?;
        let mut words = [0; RECORD_WORDS];
        for word in &mut words {
            *word = reader.u32()?;
        }
        let entries = ArenaEntries::from_words(words);
        let entries = if map {
            CollectionStorage::Map(entries)
        } else {
            CollectionStorage::Set(entries)
        };
        Ok(Self { object, entries })
    }
}
