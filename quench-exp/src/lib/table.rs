//! The table library's `sort` (`sort.rs`); the rest of the library is QuenchCode (`qc/lib/table.qc`).

use super::{module, sort};

pub fn open(vm: &mut crate::vm::Vm) {
    module(vm, "table", &[("sort", sort::sort)]);
}
