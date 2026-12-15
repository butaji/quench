//! The submodules of `stage` and the names they export: `stage` re-exports them whole, so the
//! stage's callers see one set of names.

#[path = "arena.rs"]
mod arena;
#[path = "cells.rs"]
mod cells;
#[path = "table.rs"]
mod table;
#[path = "window.rs"]
mod window;
#[path = "words.rs"]
pub(super) mod words;
#[path = "kinds.rs"]
mod kinds;

pub use kinds::{AllocKind, CallKind};
pub use words::{StagedRecordSpace, run_words_loop, word_bytes, word_offset};
pub(in crate::staged) use words::choose_decided;
pub use arena::{ArenaStage, Family, Id, IdField, Resolve, family_base};
pub(crate) use arena::{id_of_bits, id_of_index, load_id};
pub use cells::{LoadCell, StoreCell};
pub use table::{ImageWord, Table};
pub use window::{Passed, fill_by_rows};
