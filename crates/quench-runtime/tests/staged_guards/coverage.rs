//! The coverage tests: the staged rows decode to what their selectors and aliases name, and the
//! staged encoders round-trip through their decode arms.
//!
//! Each concern is a child module of `coverage/`: the staged rows' encoders, row selectors and aliases,
//! and the lane handlers' structure (`stencil_rows`), with the source scan they share (`scan`).

use quench_runtime::staged::Operation;

#[path = "coverage/aliases.rs"]
mod aliases;
#[path = "coverage/encoders.rs"]
mod encoders;
#[path = "coverage/row_selectors.rs"]
mod row_selectors;
#[path = "coverage/scan.rs"]
mod scan;
#[path = "coverage/stencil_rows.rs"]
mod stencil_rows;

/// A staged row as the tests decode it: `staged::Operation` with no attachment.
type Row = Operation<u64, ()>;
