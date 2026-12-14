//! Snapshot records of arrays, plain objects, functions, symbols and collections.

use super::*;
use crate::heap::{ArenaEntries, RECORD_WORDS};

impl ArrayObject {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        if self.is_inline_elements() {
            // The copy's run lives in a scratch arena for this write only: the heap is shared here.
            let mut scratch = crate::heap::ElementArena::default();
            let object = &self.object;
            let mut copy = Object::from_header(object.meta(), object.aux(), object.payload);
            copy.materialize_inline_array_elements(&mut scratch);
            return write_object(writer, extras, &scratch, &copy);
        }
        write_object(writer, extras, elements, &self.object)
    }

    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> SnapshotResult<Self> {
        let (object, elements) = read_object_and_elements(reader, arena)?;
        if !object.is_array() {
            return Err(SnapshotError(
                "snapshot array without its array flag".into(),
            ));
        }
        Ok(Self::attach(object, elements, extras))
    }
}

impl Object {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        write_object(writer, extras, elements, self)
    }

    #[inline]
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> SnapshotResult<Self> {
        read_object(reader, extras, arena)
    }
}

impl FunctionRecord {
    #[inline]
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        extras: &ExtrasArena,
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        let Self { object, env, kind } = self;
        // The creation realm, when overridden, is written with the object's extras.
        write_object(writer, extras, elements, object)?;
        writer.value(*env);
        kind.write_snapshot(writer);
        Ok(())
    }

    #[inline]
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> SnapshotResult<Self> {
        Ok(Self {
            object: read_object(reader, extras, arena)?,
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
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
    ) -> SnapshotResult<Self> {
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
        elements: &ElementArena,
    ) -> SnapshotResult<()> {
        writer.bool(matches!(self.entries, CollectionStorage::Map(_)));
        self.write_body(writer, extras, elements)
    }

    #[inline]
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> SnapshotResult<Self> {
        let map = reader.bool()?;
        Self::read_body(reader, extras, arena, map)
    }

    /// The object of a Map or a Set, then its entries record: the runs stay in the collection
    /// arenas, which a snapshot maps verbatim, so the record's words are all that is written.
    fn write_body(&self, writer: &mut Writer, extras: &ExtrasArena, elements: &ElementArena) -> SnapshotResult<()> {
        write_object(writer, extras, elements, &self.object)?;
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

    fn read_body(
        reader: &mut Reader<'_>,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
        map: bool,
    ) -> SnapshotResult<Self> {
        let object = read_object(reader, extras, arena)?;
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
