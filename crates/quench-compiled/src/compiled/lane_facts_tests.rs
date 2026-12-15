use crate::compiled_unit_tests::prelude::*;
use crate::compiled::tier_policy::PRIOR_BYTECODES;
use crate::compiled::object_slots::NativeFieldLoad;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::machine::{
        MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
    };
use quench_runtime::vm::specializer::Specializer as _;

use crate::compiled::lane_facts::*;

#[test]
fn a_straight_line_unit_repays_its_entry_from_its_ops() {
    // A straight-line body without calls runs each of its ops once per entry: at the seed rows one op saves
    // 40 - 20 = 20 Ir going to the stencil, and BodyEntry is 1320 Ir. 66 ops save exactly the entry; 67 save 20 more.
    let tiers = tier_policy::STATIC_ROWS;
    let entry = |length: usize| EntryWork {
        loop_work: LoopWork::None,
        calls: false,
        length,
    };
    let base = quench_runtime::jit_mode::Tier::Base;
    assert!(!entry(66).amortizes(tiers, base));
    assert!(entry(67).amortizes(tiers, base));
}
