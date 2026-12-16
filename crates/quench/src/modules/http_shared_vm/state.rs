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
}

crate::host::startup_snapshot::snap_fields!(State {
    parsers,
    intrinsics,
} quiescent(parsers.is_empty(), "an HTTP connection") snapped(intrinsics) cleared(parsers));

