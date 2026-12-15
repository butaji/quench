use super::super::LaneHelper;
use super::call_plan::DirectFacts;
use super::*;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use crate::compiled::Refusal;
use crate::compiled::stitcher::{Piece, straight};
use quench_bjit::{HOLES, call, padded_holes};

pub mod entry;
pub mod place;
use entry::{guard_mask, loop_shape_count};
pub use entry::{EntryRow, INT32_BIT, entry_rows};
pub mod exits;
pub mod proven;
pub use exits::Target;
use exits::{Leaves, append_routines, exit_addresses, exit_targets};
pub use place::SymbolSite;
pub use place::place_rows;
use place::placed_rows;
use proven::Proven;

mod jump;
pub use jump::*;
mod ending;
pub use ending::*;
mod thunk;
pub use thunk::*;
mod leave;
pub use leave::*;
mod parts;
use parts::*;
mod assemble;
pub(super) use assemble::{Linked, link};
use assemble::*;
mod row_map;
use row_map::*;
mod census;
use census::*;

#[path = "link/layout.rs"]
pub mod layout;
pub use layout::{Layout, spill_list};

#[path = "link/linking.rs"]
pub mod linking;
use linking::*;

#[path = "link/linked.rs"]
pub mod linked;
use linked::*;
