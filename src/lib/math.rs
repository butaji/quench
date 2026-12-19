//! The `math` library's generator: its functions and constants are QuenchCode (`qc/lib/math.qc`);
//! `random` and `randomseed` keep the state of lmathlib.c's xoshiro256** in `random`.

use super::{module, random};
use crate::vm::{NativeFn, Vm};

pub(crate) const FUNCS: &[(&str, NativeFn)] = &[("random", random::random), ("randomseed", random::randomseed)];

/// Installs `math.random` and `math.randomseed` and seeds the generator from the clock, as Lua
/// does at startup.
pub fn open(vm: &mut Vm) {
    module(vm, "math", FUNCS);
    random::seed_from_clock();
}
