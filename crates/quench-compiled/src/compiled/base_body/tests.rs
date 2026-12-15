use crate::compiled_unit_tests::prelude::*;
use crate::compiled::base_region::callees::{Callees, InlineBody};
use crate::compiled::base_region::function::{Body, BodySpec, ClassProto, build_body};
use crate::compiled::base_region::{Known, RealmProof, SymbolSite};
use crate::compiled::lane_facts::bind_callees;
use crate::compiled::region_facts::StableFacts;
use quench_runtime::bytecode::{Atom, FieldLookup, Register, WideInstruction};
use quench_runtime::typed_ir::Type;
use quench_runtime::vm::global_facts::GlobalTable;
use crate::compiled::base_body::lane_methods::{CompiledBaseBodyVm, LaneMethodOps2, LaneMethodOps3};
use quench_runtime::bytecode::{
    ControlFlowLayout, Function, Operand, ResidualProgram, };
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::vm::specializer::Specializer as _;
use crate::compiled::object_slots::NativeFieldLoad;

use crate::test_oracle::{Expect, Run, Tier, assert_tier_agrees_after};
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::tier_events::Event;
use quench_runtime::{Engine, DepthCap};
#[path = "tests/field_and_property_access.rs"]
mod field_and_property_access;

#[path = "tests/inlined.rs"]
pub mod inlined;
#[path = "tests/returns.rs"]
pub mod returns;
/// What a program prints, run in the interpreter and under `--b-jit`, and the runs of lane bodies
/// the second made (all, and those that completed their activation).
pub fn run_both(source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_in(DepthCap::B_JIT, source)
}

/// `run_both` with the compiled run under `mode`.
pub fn run_in(mode: DepthCap, source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_after(mode, &[], source)
}

/// `run_in` of `source` after the global scripts `scripts` (source and name) ran in the same realm: what they declare
/// is retained in the realm's records when `source` runs. The oracle has the tiers agree and engage; the printed lines
/// come twice, as the two runs share them.
pub fn run_after(
    mode: DepthCap,
    scripts: &[(&str, &str)],
    source: &str,
) -> (Vec<String>, Vec<String>, [usize; 2]) {
    let tier = if mode == DepthCap::U_JIT {
        Tier::UJit
    } else {
        Tier::BJit
    };
    let run = assert_tier_agrees_after(scripts, source, tier, Expect::ENGAGED);
    let runs = [Event::Entered, Event::Returned].map(|event| run.events.count(event) as usize);
    (run.outcome.printed.clone(), run.outcome.printed, runs)
}

/// Whether the b-jit ran the hot loop of `run` whole as a region: a top-level loop runs as a region
/// that inlines its small callees (the tiering design), so their bodies need not run at all; it
/// was entered and no run of it left.
pub fn ran_whole_in_a_region(run: &Run) -> bool {
    run.events.count(Event::OsrEntered) > 0
        && run.events.count(Event::OsrLeft) == 0
        && run.events.leaves() == 0
}

/// Runs `source` and checks that every activation the tier ran completed in it: the interpreter's
/// output, no leave, and enough work to show the tier ran: bodies that ran many times, or the
/// driving loop as a region that inlined the callees and never left (`ran_whole_in_a_region`).
fn assert_bodies_never_leave(source: &str) {
    let run = assert_tier_agrees_after(&[], source, Tier::BJit, Expect::ENGAGED);
    let [runs, returns] = [Event::Entered, Event::Returned].map(|event| run.events.count(event));
    assert_eq!(returns, runs, "a body run left: {:?}", run.events);
    assert!(
        runs > 100 || ran_whole_in_a_region(&run),
        "neither did bodies run (only {runs}) nor a region run the loop whole: {:?}",
        run.events
    );
}

#[path = "tests/loops.rs"]
mod loops;
#[path = "tests/calls.rs"]
mod calls;
#[path = "tests/values.rs"]
mod values;
#[path = "tests/handlers.rs"]
mod handlers;
#[path = "tests/scopes_classes.rs"]
mod scopes_classes;
#[path = "tests/realms_globals.rs"]
mod realms_globals;
