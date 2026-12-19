//! The QuenchCode programs the dev tools run on the bytecode VM (mix, the interpreters the
//! projections specialize, the algebras, the unfolding of prim bodies), named by their files and
//! read from disk when used: an edit takes effect on the next run, with no rebuild. The programs
//! the release binary runs are compiled into it instead (`native`).

use crate::dev::session::root;

/// A program: its files relative to the crate root, in load order.
#[derive(Clone, Copy)]
pub struct Source(pub &'static [&'static str]);

impl Source {
    /// The files' text as they are on disk now, concatenated.
    pub fn text(self) -> Result<String, String> {
        self.0.iter().map(|p| read(p)).collect()
    }
}

/// One file of the crate as it is on disk now.
pub fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(root().join(path)).map_err(|e| format!("{path}: {e}"))
}
