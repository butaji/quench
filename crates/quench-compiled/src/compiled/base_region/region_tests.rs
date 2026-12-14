use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::LaneHelpers;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{self, Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::typed_ir::{Representation, Type};
use quench_runtime::value::Value;
use quench_runtime::vm::in_presence::InPresence;
use std::collections::BTreeMap;
use std::sync::Mutex;
use crate::compiled::base_region::function::inlined_exit_key;
use crate::compiled::base_region::sites::*;
use crate::compiled::base_region::decode::*;
use crate::compiled::base_region::entry_facts::*;
use crate::compiled::base_region::globals::*;
use crate::compiled::base_region::link::SymbolSite;
use crate::compiled::base_region::link::row_entries;
use crate::compiled::base_region::link::*;
use crate::compiled::base_region::plan::*;
use crate::compiled::base_region::repr::*;
use crate::compiled::base_region::resume::ResumeTable;
use crate::compiled::base_region::resume::*;
use crate::compiled::base_region::span::*;
use crate::compiled::base_region::steps::covers;
use crate::compiled::base_region::steps::*;
use crate::compiled::base_region::stitch::*;
use crate::compiled::base_region::webs::*;

use crate::compiled_ext_traits::*;
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::tier_events::{Event, TierEvents};
use quench_runtime::{Engine, ExecutionMode, JitMode};

/// What a program printed in the interpreter and as BaseJIT loop regions (`--b-jit`), the runs of
/// lane-ABI regions the second made (all, and what they did: `Event::OsrLent` and its kin).
struct Regions {
    interpreted: Vec<String>,
    compiled: Vec<String>,
    runs: u64,
    kinds: TierEvents,
}

/// Runs `source` in both modes; a loop of a function entered once runs as a region.
fn run_regions(source: &str) -> Regions {
    let program = Engine::specialize(source, "base-region.js").unwrap();
    let printed = |mode: ExecutionMode| {
        let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut vm = quench_runtime::test_support::vm(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        vm.programs.disable_js_entry_specializations();
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        (output.take(), vm.tier_events().clone())
    };
    let (interpreted, _) = printed(ExecutionMode::Interpreted);
    let (compiled, kinds) =
        quench_runtime::jit_mode::with_mode(JitMode::BaseOnly, || printed(ExecutionMode::Compiled));
    Regions {
        interpreted,
        compiled,
        runs: kinds.count(Event::OsrRun),
        kinds,
    }
}

/// A hot loop that calls a small function by its global name: the call site inlines the callee (its
/// dead implicit `return undefined` dropped, its constants folded), whose window starts past the frame's
/// environment window, and the region runs with no leave but where the loop ends.
#[test]
fn a_hot_loop_calling_a_small_function_by_name_runs_as_a_region_with_the_callee_inlined() {
    let ran = run_regions(
        "function sq(x) { return x * x; }
         function run(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + sq(i & 7)) | 0; return s; }
         print(run(40000)); print(run(10));",
    );
    assert_eq!(ran.interpreted, ran.compiled);
    assert!(ran.runs > 0, "the loop runs as a region: {:?}", ran.kinds);
}

/// A guard that fails inside the inlined callee of a region (an int32 overflow after some iterations
/// of the callee's own loop) leaves inside the callee: the lane makes its activation from the registers
/// the region held for it, the interpreter finishes the callee and the loop, and the output is the
/// interpreter's.
#[test]
fn a_guard_failing_inside_an_inlined_callee_resumes_in_the_callee() {
    let ran = run_regions(
        "function walk(n, x) { var s = 0, i = 0; while (i < n) { s = s + x; i = i + 1; } return s; }
         function run(m) { var t = 0; for (var j = 0; j < m; j++) { t = (t + walk(4, j < 30000 ? 3 : 1000000000)) | 0; } return t; }
         print(run(32000));",
    );
    assert_eq!(ran.interpreted, ran.compiled);
    // The callee is loaded by its global name, a row of `run`'s loop (`LoadNameCall`), so that loop is a
    // region with `walk` inlined, and the failing guard leaves inside the inlined callee (`Event::OsrInlined`).
    assert!(
        ran.kinds.count(Event::OsrInlined) > 0,
        "the region leaves inside its inlined callee: {:?}",
        ran.kinds
    );
}

/// A callee too large or too varied to inline, whose body is published, is called by its entry from the
/// region: a call keeps its call row (`planning::interprets`), so the loop that calls it runs as a region and
/// lends its frame to the callee (`Event::OsrLent`), and the output is the interpreter's.
#[test]
fn a_loop_calling_a_published_body_runs_as_a_region_that_lends_its_frame() {
    let ran = run_regions(
        "function work(a) { var s = 0; for (var k = 0; k < 4; k++) s = s + Math.floor((a + k) / 3); return s; }
         function warm(f) { var t = 0; for (var i = 0; i < 2000; i++) t = (t + f(i)) | 0; return t; }
         function run(n, f) { var s = 0; for (var i = 0; i < n; i++) s = (s + f(i)) | 0; return s; }
         print(warm(work)); print(run(40000, work)); print(run(30, work));",
    );
    assert_eq!(ran.interpreted, ran.compiled);
    assert!(
        ran.kinds.count(Event::OsrLent) > 0,
        "the region lends its frame to the callee: {:?}",
        ran.kinds
    );
}

#[test]
fn only_repeated_interpreter_steps_outweigh_dispatch_savings() {
    use crate::compiled::base_region::function::planning::interpreted_loop;
    let once = [(0, true, None), (1, false, None), (2, false, Some(1)), (3, true, None)];
    assert_eq!(interpreted_loop(Ending::Body, once.into_iter()), None);
    assert_eq!(interpreted_loop(Ending::Region, once.into_iter()), Some(0));

    let nested = [(0, false, None), (1, true, None), (2, false, Some(2)), (3, false, Some(0))];
    assert_eq!(interpreted_loop(Ending::Body, nested.into_iter()), Some(1));
    let header = [(0, true, None), (1, false, Some(0))];
    assert_eq!(interpreted_loop(Ending::Body, header.into_iter()), Some(0));
}
