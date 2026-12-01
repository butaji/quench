//! Whole interpreted indexed-read compositions, including call/lane entry, proof
//! establishment, register writes, branches and dispatch. Counts are explicit guest
//! arguments. The zero-step control includes the call, not a per-step cost estimate.

use super::*;
extern crate test;
use super::super::operations::ADDITION;
use crate::test_host::TestHost;
use std::hint::black_box;
use test::Bencher;

const ELEMENTS: usize = 1024;
const SHORT_STEPS: usize = 64;

fn indexed_composition<const DEPENDENT: bool, const STEPS: usize>(b: &mut Bencher) {
    // Both routes visit identical slots and return identical sums. The dependent
    // route obtains its next cursor from the loaded value, including the wrap edge.
    // Keep the addition's operand dynamic so guest Number semantics stay involved.
    let dependency = if DEPENDENT { "cursor = value;" } else { "" };
    let source = format!(
        r#"
        var input = [];
        for (var i = 0; i < {ELEMENTS}; i++) input.push((i + 1) % {ELEMENTS} - 1);
        function indexed(input, steps, addend) {{
            var cursor = -1, sum = 0;
            for (var step = 0; step < steps; step++) {{
                var value = input[++cursor] + addend;
                {dependency}
                sum += value;
            }}
            return sum;
        }}
    "#
    );
    let program = crate::Engine::specialize(&source, "indexed-composition.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Interpreted);
    vm.execute(&program).unwrap();
    let input_name = vm.lookup_atom("input").unwrap();
    let callee_name = vm.lookup_atom("indexed").unwrap();
    // Both remain rooted in the guest global object throughout repeated calls.
    let input = vm.own_property(vm.realm.globals, input_name).unwrap();
    let callee = vm.own_property(vm.realm.globals, callee_name).unwrap();
    let args = [input, Value::integer(STEPS as i32), Value::integer(0)];
    let expected: i32 = (0..STEPS)
        .map(|index| ((index + 1) % ELEMENTS) as i32 - 1)
        .sum();
    let call = |vm: &mut Vm| {
        vm.call_value(
            &program,
            black_box(callee),
            Value::UNDEFINED,
            black_box(&args),
        )
        .unwrap()
    };
    assert!(STEPS <= ELEMENTS);
    assert_eq!(call(&mut vm), Value::integer(expected));
    if STEPS != 0 {
        assert_measured_loop_derives_handler(&program, &mut vm);
    }
    b.iter(|| {
        black_box(call(black_box(&mut vm)));
    });
    assert_eq!(call(&mut vm), Value::integer(expected));
    assert!(vm.frames.is_empty());
    assert!(vm.active_call_roots.is_empty());
}

/// Checks that a non-zero-step composition's measured loop derives the production read handler.
fn assert_measured_loop_derives_handler(program: &crate::ResidualProgram, vm: &mut Vm) {
    // Verify the measured loop actually derives the production handler. The zero
    // control never enters its loop and need not derive a lane view.
    // Inspect after the untimed call; the timing loop performs no census work.
    let function = (0..program.function_count())
        .find(|&index| {
            program
                .function_get(index)
                .unwrap()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "indexed")
        })
        .unwrap();
    let views = vm.programs.views_in_lane(ProgramId::MAIN).unwrap();
    let view = super::super::program_store::derived_lane_view(&views[function]).unwrap();
    // merge: no fused update/read/add row exists on either branch; the census counts the generic keyed read row (`element_read_row`).
    let proved = super::super::dispatch_fast::element_read_row() as Handler as *const ();
    let sites = view
        .records
        .iter()
        .filter(|record| {
            let ip = record.get();
            // SAFETY: the untimed call ended; live records and their held headers belong
            // to this view, and no VM execution mutates them during this inspection.
            let handler = unsafe {
                if (*ip).handler == loop_header_miss as Handler as *const () {
                    (*header_site_in_lane(ip)).header_handler.get()
                } else {
                    (*ip).handler
                }
            };
            handler == proved
        })
        .count();
    // merge: `sites` counts generic keyed read rows, not a fused site, so only presence is asserted.
    assert!(sites >= 1, "composition must exercise a keyed read site");
}

macro_rules! compositions {
    ($($name:ident: $dependent:literal, $steps:expr;)*) => {$(
        #[bench]
        fn $name(b: &mut Bencher) { indexed_composition::<$dependent, $steps>(b); }
    )*};
}

compositions! {
    primitive_indexed_sequential_entry: false, 0;
    primitive_indexed_dependent_entry: true, 0;
    primitive_indexed_sequential_short: false, SHORT_STEPS;
    primitive_indexed_dependent_short: true, SHORT_STEPS;
    primitive_indexed_sequential_long: false, ELEMENTS;
    primitive_indexed_dependent_long: true, ELEMENTS;
}

// A linear dyadic field is a fixed point of these stencils. Repeated calls thus
// measure real stores without including a reset loop or drifting their inputs.
const STENCIL_STRIDE: usize = ELEMENTS + 2;
const STENCIL_ROWS: usize = 3;
const STENCIL_COEFFICIENT: f64 = 0.125;
const STENCIL_INVERSE_DIVISOR: f64 = 0.5;
const STENCIL_X_SCALE: f64 = 0.0625;
const STENCIL_Y_SCALE: f64 = -0.03125;
const STENCIL_PROBE_DELTA: f64 = 0.25;
const SCHEDULE_BLOCK_STEPS: usize = 2;
const STENCIL_STREAMS: usize = 2;
const STENCIL_LOADED_NEIGHBORS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StencilPattern {
    Single,
    SuitePair,
    Blocked,
    Interleaved,
}

impl StencilPattern {
    fn paired(self) -> bool {
        self != StencilPattern::Single
    }

    fn offset(self) -> usize {
        usize::from(self == StencilPattern::SuitePair)
    }

    fn scheduled(self) -> bool {
        matches!(self, StencilPattern::Blocked | StencilPattern::Interleaved)
    }
}

struct StencilCall {
    callee: Value,
    arrays: [Value; 6],
    args: [Value; 9],
}

fn fractional_stencil(b: &mut Bencher, pattern: StencilPattern, aliased: bool, steps: usize) {
    let paired = pattern.paired();
    let offset = pattern.offset();
    let block_steps = if pattern.scheduled() {
        SCHEDULE_BLOCK_STEPS
    } else {
        1
    };
    assert!(steps.is_multiple_of(block_steps));
    let source = stencil_source(pattern, aliased, block_steps);
    let program = crate::Engine::specialize(&source, "fractional-stencil.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Interpreted);
    vm.execute(&program).unwrap();
    let call = stencil_call(&mut vm, steps);
    probe_stationary_rhs(&mut vm, &program, &call, block_steps);
    let (expected_x, expected_y, expected_return) = expected_stencil(steps, paired, offset);
    validate_stencil(
        &mut vm,
        &program,
        &call,
        &expected_x,
        &expected_y,
        expected_return,
    );
    if steps != 0 {
        check_proved_rows(&mut vm, &program, pattern, aliased, steps, block_steps);
    }
    b.iter(|| {
        black_box(call_stencil(black_box(&mut vm), &program, &call));
    });
    validate_stencil(
        &mut vm,
        &program,
        &call,
        &expected_x,
        &expected_y,
        expected_return,
    );
}

#[path = "indexed_compositions/stencil.rs"]
mod stencil;
use stencil::*;

macro_rules! stencil_compositions {
    ($($name:ident: $paired:literal, $aliased:literal, $steps:expr;)*) => {$(
        #[bench]
        fn $name(b: &mut Bencher) { fractional_stencil(b, if $paired { StencilPattern::SuitePair } else { StencilPattern::Single }, $aliased, $steps); }
    )*};
}

macro_rules! schedule_compositions {
    ($($name:ident: $pattern:ident, $aliased:literal, $steps:expr;)*) => {$(
        #[bench]
        fn $name(b: &mut Bencher) { fractional_stencil(b, StencilPattern::$pattern, $aliased, $steps); }
    )*};
}

schedule_compositions! {
    primitive_schedule_blocked_alias_entry: Blocked, true, 0;
    primitive_schedule_blocked_alias_short: Blocked, true, SHORT_STEPS;
    primitive_schedule_blocked_alias_long: Blocked, true, ELEMENTS;
    primitive_schedule_blocked_separate_entry: Blocked, false, 0;
    primitive_schedule_blocked_separate_short: Blocked, false, SHORT_STEPS;
    primitive_schedule_blocked_separate_long: Blocked, false, ELEMENTS;
    primitive_schedule_interleaved_alias_entry: Interleaved, true, 0;
    primitive_schedule_interleaved_alias_short: Interleaved, true, SHORT_STEPS;
    primitive_schedule_interleaved_alias_long: Interleaved, true, ELEMENTS;
    primitive_schedule_interleaved_separate_entry: Interleaved, false, 0;
    primitive_schedule_interleaved_separate_short: Interleaved, false, SHORT_STEPS;
    primitive_schedule_interleaved_separate_long: Interleaved, false, ELEMENTS;
}

stencil_compositions! {
    primitive_stencil_single_alias_entry: false, true, 0;
    primitive_stencil_single_alias_short: false, true, SHORT_STEPS;
    primitive_stencil_single_alias_long: false, true, ELEMENTS;
    primitive_stencil_single_separate_entry: false, false, 0;
    primitive_stencil_single_separate_short: false, false, SHORT_STEPS;
    primitive_stencil_single_separate_long: false, false, ELEMENTS;
    primitive_stencil_pair_alias_entry: true, true, 0;
    primitive_stencil_pair_alias_short: true, true, SHORT_STEPS;
    primitive_stencil_pair_alias_long: true, true, ELEMENTS;
    primitive_stencil_pair_separate_entry: true, false, 0;
    primitive_stencil_pair_separate_short: true, false, SHORT_STEPS;
    primitive_stencil_pair_separate_long: true, false, ELEMENTS;
}
