//! The host side of `http`: the message parsers its connections read with, by id, and the
//! module's intrinsics.

use super::parser::Parser;
use super::Intrinsics;
use crate::handle_table::HandleTable;

#[derive(Default)]
pub(crate) struct State {
    pub(crate) parsers: HandleTable<Parser>,
    pub(crate) intrinsics: Option<Intrinsics>,
}

impl State {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn add_parser(&mut self, parser: Parser) -> u64 {
        self.parsers.insert(parser)
    }

    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use crate::host::startup_snapshot::require_quiescent;
        use quench_runtime::snapshot::Snap;
        let Self {
            parsers,
            intrinsics,
        } = self;
        require_quiescent(parsers.is_empty(), "an HTTP connection")?;
        intrinsics.snap(writer)
    }

    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.parsers.clear();
        self.intrinsics = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
