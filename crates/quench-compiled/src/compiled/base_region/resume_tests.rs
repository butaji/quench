use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::link::Target;
use crate::compiled::base_region::*;
use crate::compiled::base_region::arg_facts::ArgFacts;
use crate::compiled_ext_traits::*;
use quench_bjit::HOLES;
use quench_runtime::vm::engine_types::ResumeTable;
use crate::compiled::LaneHelpers;
use crate::compiled::base_region::decode::*;
use crate::compiled::base_region::entry_facts::*;
use crate::compiled::base_region::function::inlined_exit_key;
use crate::compiled::base_region::globals::*;
use crate::compiled::base_region::link::SymbolSite;
use crate::compiled::base_region::link::row_entries;
use crate::compiled::base_region::link::*;
use crate::compiled::base_region::plan::*;
use crate::compiled::base_region::repr::*;
use crate::compiled::base_region::resume::*;
use crate::compiled::base_region::sites::*;
use crate::compiled::base_region::span::*;
use crate::compiled::base_region::steps::covers;
use crate::compiled::base_region::steps::*;
use crate::compiled::base_region::stitch::*;
use crate::compiled::base_region::webs::*;
use crate::compiled::base_rows::{self, Heap, HeapRow};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled::lane_unit::{InlinedCall, Origin};
use crate::compiled::osr_loop::LoopRegion;
use crate::compiled::{ElementViews, NativeFieldLoad};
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

use crate::compiled::base_region::resume::*;

/// The table finds each stub by PC and nothing between or outside them.
#[test]
fn the_table_finds_each_stub_by_pc() {
    let table = ResumeTable {
        thunk: 90,
        pcs: [4, 5, 9].into(),
        offsets: [10, 30, 50].into(),
    };
    assert_eq!(
        [4, 5, 9].map(|pc| table.stub(pc)),
        [Some(10), Some(30), Some(50)]
    );
    assert_eq!([3, 6, 8, 10].map(|pc| table.stub(pc)), [None; 4]);
    assert_eq!((table.thunk(), ResumeTable::empty().stub(0)), (90, None));
}

/// The header and backedge of the function's first loop: the backward jump, and the header it targets.
#[cfg(all(target_arch = "x86_64"))]
fn loop_bounds(decoded: &[quench_runtime::bytecode::WideInstruction]) -> (u32, u32) {
    decoded
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op().immediate_role()
                == quench_runtime::bytecode::ImmediateRole::JumpTarget
                && (instruction.jump_target() as usize) <= pc)
                .then(|| (instruction.jump_target(), pc as u32))
        })
        .expect("the function has a loop")
}

#[cfg(all(target_arch = "x86_64"))]
fn loop_region(
    source: &str,
    name: &str,
) -> (quench_runtime::bytecode::ResidualProgram, usize, LoopRegion) {
    let program = quench_runtime::Engine::specialize(source, "resume.js").unwrap();
    let id = program.function_named(name).unwrap();
    let function = program.function(id);
    let decoded: Vec<_> = function.instructions().collect();
    let (header, backedge) = loop_bounds(&decoded);
    let region = crate::compiled::osr_loop::region(
        function,
        &decoded,
        &[],
        &[],
        None,
        header,
        backedge,
        crate::compiled::osr_loop::MethodCalls::Inliner,
        &|_| false,
    )
    .expect("the loop is admitted");
    (program, id, region)
}

/// A region's code has a stub at each of its PCs a row of its own runs, in order, inside the code
/// and behind its rows, and its resume thunk is the `entry_resume` routine at the end of the code.
#[cfg(target_arch = "x86_64")]
#[test]
fn a_built_region_has_a_stub_at_each_pc() {
    let (program, id, region) = loop_region(
        "function f(n){let s=0;for(let i=0;i<n;i++){s=s+i;}return s;} f(4);",
        "f",
    );
    let built = built_body(&program, id, &region);
    check_stubs(&region, &built.code, &built.resumes);
}

/// The spec of the body of function `id` of `program`, folding the facts `known` holds and proving the default realm.
#[cfg(target_arch = "x86_64")]
fn spec_of<'a>(
    program: &quench_runtime::bytecode::ResidualProgram,
    id: usize,
    known: Known<'a>,
) -> function::BodySpec<'a> {
    function::BodySpec {
        function: id as u32,
        registers: program.function(id).registers,
        known,
        realm: Some(RealmProof::default()),
        key: ArgFacts::UNKNOWN,
        widened: &[],
        seen: &[],
        kinds: &[],
        typed: &[],
        observed_args: &[],
        param_registers: &[],
    }
}

/// The region built as a body of `program`'s function `id`, with the facts its loop proves at entry.
#[cfg(target_arch = "x86_64")]
fn built_body(
    program: &quench_runtime::bytecode::ResidualProgram,
    id: usize,
    region: &LoopRegion,
) -> function::Body {
    let known = Known {
        program,
        stitch: &crate::compiled::tier_policy::STATIC_ROWS.stitch,
        stores: false,
        reads: None,
        adds: None,
        names: None,
        invalidation: None,
        constants: &[],
        typeof_names: &[],
        instanceofs: None,
        presences: None,
        fields: None,
        globals: None,
        classes: &[],
        shapes: &[],
    };
    let spec = spec_of(program, id, known);
    let helpers = crate::compiled::process_lane_helpers();
    // SAFETY: the region has no callees, so no entry cell is read.
    unsafe {
        function::build_region(
            region,
            &spec,
            ElementViews::Dense,
            &callees::Callees::default(),
            helpers,
        )
    }
    .expect("the loop has a row for each instruction")
}

/// A built region has a stub at each of its PCs a row of its own runs, in order, inside the code and behind its
/// rows, and its resume thunk is the `entry_resume` routine at the end of the code.
#[cfg(target_arch = "x86_64")]
fn check_stubs(region: &LoopRegion, code: &[u8], table: &ResumeTable) {
    assert!(
        table.pcs().first() == Some(&region.header)
            && table.pcs().windows(2).all(|pair| pair[0] < pair[1])
    );
    assert!(
        table
            .pcs()
            .iter()
            .all(|pc| (region.header..=region.backedge).contains(pc))
    );
    let offsets: Vec<usize> = table
        .pcs()
        .iter()
        .map(|pc| table.stub(*pc).unwrap())
        .collect();
    assert!(
        offsets.windows(2).all(|pair| pair[0] < pair[1]),
        "stubs are laid out in PC order"
    );
    let thunk = &routine("entry_resume").unwrap().code;
    assert_eq!(
        &code[table.thunk()..],
        thunk.as_slice(),
        "the resume thunk ends the code"
    );
    assert!(
        offsets
            .iter()
            .all(|offset| *offset > thunk_len() && *offset < table.thunk())
    );
    assert_eq!(table.stub(region.backedge + 1), None);
}

#[cfg(all(target_arch = "x86_64"))]
fn thunk_len() -> usize {
    thunk(Ending::Region, 0, 0).unwrap().len()
}

/// A loop whose operands change type mid-run leaves compiled code at a guard and resumes
/// there; every tier prints what the interpreter prints.
#[test]
fn a_loop_that_leaves_mid_iteration_resumes_with_the_interpreter_results() {
    let source = "function run(n, x) { let s = 0; for (let i = 0; i < n; i++) { s = (s + i * x) | 0; if (i % 97 === 96) x = x + 0.25; } return s; }
            let total = 0; for (let k = 0; k < 400; k++) total = (total + run(200 + (k & 7), 3)) | 0;
            print(total); print(run(5000, 7)); print(run(300, 2.5)); print(run(300, '3'));";
    let program = quench_runtime::Engine::specialize(source, "resume-differential.js").unwrap();
    let output = |compiled: bool| {
        let lines = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut vm = quench_runtime::test_support::vm(
            quench_runtime::test_host::TestHost::writing_to(lines.clone()),
        );
        if compiled {
            vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
            vm.programs.enable_js_lane_methods();
            vm.programs.disable_js_entry_specializations();
        }
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();

        lines.borrow().clone()
    };
    assert_eq!(output(true), output(false));
}
