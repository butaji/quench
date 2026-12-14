//! Snapshot records of symbols. Arrays, objects, functions and collections are record images
//! (`records::image`), so they have no per-record encoding.

use super::*;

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
