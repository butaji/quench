//! OSR compilation tests: lane unit loops.

use super::*;

/// A `Return` inside the loop completes the activation through the lane unit, not an
/// exit: the loop's native run count stays above its exits and the result matches.
/// The index of the function named `name` in `program`.
fn function_index_named(program: &quench_runtime::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

#[test]
fn a_return_inside_a_loop_completes_through_the_lane_unit() {
    crate::compiled::tier_policy::force_admission();
    let program = quench_runtime::Engine::specialize(
        "function cmp(a, b) { var i = a.length; while (--i >= 0) { var r = a[i] - b[i]; if (r != 0) return r; } return 0; }
         var a = [], b = [];
         for (var i = 0; i < 200; i++) { a.push(i * 3 & 255); b.push(i * 3 & 255); }
         var s = 0;
         for (var k = 0; k < 3000; k++) {
           b[k % 200] = (k & 1) ? a[k % 200] + 1 : a[k % 200];
           s = (s + cmp(a, b) * (k % 7)) | 0;
           b[k % 200] = a[k % 200];
         }
         print(s);",
        "lane-osr-return.js").unwrap();
    let expected = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    quench_runtime::test_support::execute(
        &mut quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::writing_to(
            expected.clone(),
        )),
        &program,
    )
    .unwrap();
    let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::writing_to(
        output.clone(),
    ));
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(
        &mut vm,
        quench_runtime::ExecutionMode::Compiled,
    );
    vm.programs.enable_js_jit_diagnostics();
    vm.programs.enable_js_lane_methods();
    vm.programs.disable_js_entry_specializations();
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    assert_eq!(*output.borrow(), *expected.borrow());
    let function_id = function_index_named(&program, "cmp");
    let views = vm
        .programs
        .views_in_lane(super::super::super::program_store::ProgramId::MAIN)
        .unwrap();
    let osr = views
        .get(function_id)
        .and_then(super::super::super::program_store::derived_lane_view)
        .unwrap()
        .osr_diagnostics();
    assert!(
        osr.native_region_runs > 0,
        "the return loop ran natively: {osr:?}"
    );
    assert_eq!(
        osr.exits, 0,
        "a return inside the loop is a completion, not an exit: {osr:?}"
    );
}

/// An inlining loop region maps onto a lane unit with one frame, inlined origins and a
/// call marker, before it is offered to `RegionSpecializer`.
#[test]
fn an_inlining_region_maps_onto_a_lane_unit() {
    let program = quench_runtime::Engine::specialize(
        "function callee(o){ return o.x; } function caller(o){ let s=0; for(let i=0;i<10;i++){ s += o.callee(o); } return s; } caller({callee: callee, x: 1});",
        "inlining-unit.js").unwrap();
    let named = |wanted: &str| {
        program
            .functions
            .iter()
            .position(|body| {
                body.header()
                    .name
                    .is_some_and(|name| &program.atoms[name as usize] == wanted)
            })
            .unwrap() as u32
    };
    let (caller_id, callee_id) = (named("caller"), named("callee"));
    let function = program.function(caller_id as usize);
    let decoded: Vec<_> = function.instructions().collect();
    let constants: Vec<quench_runtime::Value> = program
        .constants
        .iter()
        .map(|constant| {
            super::super::super::facts::immediate(constant)
                .unwrap_or(quench_runtime::Value::UNDEFINED)
        })
        .collect();
    let live = program.register_root_masks(caller_id).unwrap();
    let callee = program.function(callee_id as usize);
    let mut resolve = |_chain: &[super::super::super::FieldUse],
                       _source: super::super::super::osr_loop::CalleeSource| {
        Some(super::super::super::osr_loop::InlineCallee {
            callee: quench_runtime::Value::UNDEFINED,
            function: callee_id,
            params: callee.params,
            registers: callee.registers,
            instructions: callee.instructions().collect(),
            live: program.register_root_masks(callee_id).unwrap(),
        })
    };
    let (header, backedge) = decoded
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op().immediate_role()
                == quench_runtime::bytecode::ImmediateRole::JumpTarget
                && (instruction.jump_target() as usize) <= pc)
                .then(|| (instruction.jump_target(), pc as u32))
        })
        .expect("the caller has a loop");
    let region = super::super::super::osr_loop::inline_region(
        function,
        &decoded,
        &constants,
        &program.field_sites,
        live,
        header,
        backedge,
        &mut resolve,
    )
    .expect("the loop inlines");
    let (unit, _) = inlining_unit(&region, &program).expect("the region maps onto a lane unit");
    assert_eq!(unit.frames.len(), 1, "one inlined frame");
    assert!(
        unit.origins
            .iter()
            .any(|origin| matches!(origin, lane_unit::Origin::Inlined { .. })),
        "inlined origins"
    );
    assert!(!unit.markers.is_empty(), "the call marker");
}

/// An inlined callee's loop executes through the lane unit when it lowers.
#[test]
fn an_inlined_call_loop_runs_through_the_lane_unit() {
    let program = quench_runtime::Engine::specialize(
        "function callee(o){ return o.x; } function caller(o){ let s=0; for(let k=0;k<2000;k++){ for(let i=0;i<100;i++){ s=(s+callee(o))|0; } } return s; } throw caller({x:1});",
        "lane-osr-inline.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(
        &mut vm,
        quench_runtime::ExecutionMode::Compiled,
    );
    vm.programs.enable_js_jit_diagnostics();
    vm.programs.enable_js_lane_methods();
    vm.programs.disable_js_entry_specializations();
    let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
    assert_eq!(
        error.thrown_value(),
        Some(quench_runtime::Value::integer(200_000))
    );
    assert!(
        vm.tier_events()
            .count(quench_runtime::vm::tier_events::Event::OsrRun)
            > 0,
        "the inlining lane OSR path ran"
    );
}

/// A call of a small callee in a hot loop is no leave of the region: the callee inlines, its result
/// is the call's register, which the loop's own rows read, and no run ends at the call. (The sum
/// stays an int32, so no overflow guard leaves either.)
#[test]
fn a_call_in_a_loop_region_runs_as_a_call_row() {
    let (output, osr) = quench_runtime::jit_mode::with_mode(
        quench_runtime::JitMode::BaseOnly,
        || {
            osr_run(
        "function bump(n) { return n * 3 + 1; }
         function sum(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + bump(i & 1023)) | 0; } return s; }
         print(sum(200000));", "sum")
        },
    );
    assert_eq!(output, ["306762080"]);
    assert_eq!(osr.exits, 0, "the call is no exit: {osr:?}");
}

/// A callee that throws inside a region's loop ends the run at its call (the callee's activation
/// is the lane's now), and the caller's handler catches it as the interpreter's does.
#[test]
fn a_throwing_callee_in_a_loop_region_is_caught_as_in_the_interpreter() {
    let (output, _) = quench_runtime::jit_mode::with_mode(
        quench_runtime::JitMode::BaseOnly,
        || {
            osr_run(
        "function pick(n) { if (n === 150000) throw new Error('at ' + n); return n + 1; }
         function sum(n, f) { var s = 0; try { for (var i = 0; i < n; i++) { s = (s + f(i)) | 0; } } catch (e) { print(e.message + ' after ' + s); } return s; }
         print(sum(200000, pick));", "sum")
        },
    );
    assert_eq!(output.len(), 2);
}

/// A callee that changes what the loop's entry recorded (a field, an array's length, a capture)
/// is seen by the rows after the call, which read it live.
#[test]
fn a_callee_that_changes_the_loops_snapshot_is_seen_after_the_call() {
    let (output, _) = quench_runtime::jit_mode::with_mode(
        quench_runtime::JitMode::BaseOnly,
        || {
            osr_run(
        "var box = { n: 1 }, xs = [1, 2, 3], shared = 0;
         function grow(i) { box.n = box.n + 1; xs.push(i); shared = shared + 1; return 0; }
         function run(n) { var t = 0; for (var i = 0; i < n; i++) { grow(i); t = (t + box.n + xs.length + shared) | 0; } return t; }
         print(run(100000));", "run")
        },
    );
    assert_eq!(output.len(), 1);
}

/// An index `base + counter * scale` whose last element is the array's last (`60000 - 1`) runs natively; one
/// element further (the length), or before the first, is the entry's exact leave, and the interpreter's
/// read of the element past the array (`undefined`, so a `NaN` sum) is the result either way. A negative
/// scale reaches back from its base.
#[test]
fn an_affine_index_at_the_ends_of_its_array_leaves_the_entry_as_the_interpreter_does() {
    crate::compiled::tier_policy::force_admission();
    let (output, _) = osr_run(
        "var data = new Float64Array(60000); for (var j = 0; j < data.length; j++) data[j] = j % 7;
         function strided(a, n, c, base) { var s = 0; for (var k = 0; k < n; k++) s += a[k * c + base]; return s; }
         var total = 0; for (var r = 0; r < 20; r++) total += strided(data, 12000, 5, 0);
         print([total, strided(data, 12000, 5, 4), strided(data, 12000, 5, 5), strided(data, 12000, -5, 59995),
                strided(data, 12000, -5, 59994), strided(data, 12000, 5, 60000)].join());", "strided");
    assert_eq!(output, ["719980,36000,NaN,35999,NaN,NaN"]);
}

/// A matrix product whose last read is the last element of its operands (`i * n + k`, `k * n + j` at
/// `n - 1`) is computed natively; with an operand one element short, the last read is the length and
/// leaves the loop's entry, which the interpreter then runs.
#[test]
fn a_matrix_product_over_arrays_one_element_short_matches_the_interpreter() {
    crate::compiled::tier_policy::force_admission();
    let (output, _) = osr_run(
        "function mm(A, B, C, n) { for (var i = 0; i < n; i++) for (var j = 0; j < n; j++) { var s = 0;
           for (var k = 0; k < n; k++) s += A[i * n + k] * B[k * n + j]; C[i * n + j] = s; } }
         var n = 48, A = new Float64Array(n * n), B = new Float64Array(n * n), C = new Float64Array(n * n), D = new Float64Array(n * n);
         for (var i = 0; i < n * n; i++) { A[i] = (i % 13) * 0.5; B[i] = (i % 7) - 3; }
         for (var r = 0; r < 4; r++) mm(A, B, C, n);
         var t = 0; for (var i = 0; i < n * n; i++) t += C[i];
         mm(A, new Float64Array(B.buffer, 0, n * n - 1), D, n);
         print([t, C[0], C[n * n - 1], D[n * n - 1], D[n * n - 2]].join());", "mm");
    assert_eq!(output, ["-447,36.5,-16,NaN,-37"]);
}
