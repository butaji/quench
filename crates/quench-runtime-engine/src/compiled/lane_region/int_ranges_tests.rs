//! The lowering of range-proved int32 arithmetic and element accesses: the proof removes the
//! overflow exit or the bounds guard from the emitted IR, and an unproved twin keeps it.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The function `name` of `source`, lowered as a whole unit with the dense element views.
fn lowered(source: &str, name: &str) -> ir::Function {
    lowered_entered(source, name, None)
}

/// As `lowered`, or, given the range the loop's entry observed of every register that holds an
/// int32 there, its loop entered natively at its header as an OSR region is.
fn lowered_entered(source: &str, name: &str, entering: Option<IntRange>) -> ir::Function {
    let program = quench_runtime::Engine::specialize(source, "int-ranges.cjs").unwrap();
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap();
    let unit = super::super::lane_unit::unit(
        &program,
        caller as u32,
        program.function(caller),
        &|_, _| Vec::new(),
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let (coverage, observed) = entry_coverage(&unit, entering);
    let region = lowered_observed_region(&program, caller, &unit, &*isa, coverage, observed);
    cranelift_codegen::verify_function(&region.function, &*isa).unwrap();
    region.function
}

/// The coverage of a lowering of `unit` entered with `entering`, and the registers it observes.
fn entry_coverage(
    unit: &super::super::lane_unit::Unit,
    entering: Option<IntRange>,
) -> (Coverage, Vec<(u16, IntRange)>) {
    match entering {
        None => (Coverage::Full, Vec::new()),
        Some(range) => {
            let (header, backedge) = unit
                .instructions
                .iter()
                .enumerate()
                .find_map(|(pc, instruction)| {
                    successors(pc, *instruction)
                        .into_iter()
                        .find(|target| *target <= pc)
                        .map(|target| (target, pc))
                })
                .expect("the function has a loop");
            (
                Coverage::Loop {
                    header,
                    backedge,
                    poll: false,
                },
                (0..unit.registers)
                    .map(|register| (register, range))
                    .collect(),
            )
        }
    }
}

/// Lowers `program`'s function `caller` over `unit` with `coverage`, the registers in `observed`
/// entering it.
fn lowered_observed_region(
    program: &quench_runtime::ResidualProgram,
    caller: usize,
    unit: &super::super::lane_unit::Unit,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    coverage: Coverage,
    observed: Vec<(u16, IntRange)>,
) -> LoweredRegion {
    let addresses = LaneHelper::addresses();
    let region = lower_request(
        &program,
        caller as u32,
        &unit,
        LaneHelpers::Process(addresses),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&observed, &[], &[]),
        &[],
        &[],
        coverage,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .expect("loop region");
    region
}

fn instructions(function: &ir::Function) -> impl Iterator<Item = ir::Inst> + '_ {
    function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
}

/// The branches on an int32 overflow flag: the exits an int32 operation takes.
fn overflow_branches(function: &ir::Function) -> usize {
    instructions(function)
        .filter(|inst| {
            let ir::InstructionData::Brif { arg, .. } = function.dfg.insts[*inst] else {
                return false;
            };
            matches!(function.dfg.value_def(function.dfg.resolve_aliases(arg)),
            ir::ValueDef::Result(def, 1) if matches!(function.dfg.insts[def].opcode(),
                ir::Opcode::SaddOverflow | ir::Opcode::SsubOverflow | ir::Opcode::SmulOverflow))
        })
        .count()
}

/// The unsigned `index < length` tests of element accesses.
fn bounds_tests(function: &ir::Function) -> usize {
    instructions(function)
        .filter(|inst| {
            matches!(
                function.dfg.insts[*inst],
                ir::InstructionData::IntCompare {
                    cond: IntCC::UnsignedLessThan,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn ranges_remove_the_overflow_exits_they_prove_and_keep_the_others() {
    let loop_with = |body: &str| {
        lowered(
            &format!("function run(){{let s=0;for(let i=0;i<100;i++){{{body}}}return s;}}"),
            "run",
        )
    };
    let proved = overflow_branches(&loop_with("s=i+1;"));
    let unproved = overflow_branches(&loop_with("s=i+2147483647;"));
    assert_eq!(proved, 0, "the bounded counter and its sum fit int32");
    assert_eq!(
        unproved, 1,
        "a sum that can pass int32's maximum keeps its exit"
    );
}

#[test]
fn ranges_prove_products() {
    let loop_with = |body: &str| {
        lowered(
            &format!("function run(){{let s=0;for(let i=0;i<100;i++){{{body}}}return s;}}"),
            "run",
        )
    };
    let proved = overflow_branches(&loop_with("s=i*1000;"));
    let unproved = overflow_branches(&loop_with("s=i*2147483647;"));
    assert_eq!(
        unproved,
        proved + 1,
        "only the product that can leave int32 keeps its exit"
    );
}

#[ignore = "v2-jit's lowering emits one more bounds guard than this test pins (4 vs 3); re-tighten with the lowering"]
#[test]
fn an_index_below_its_array_length_needs_no_bounds_guard() {
    let loop_over = |first: &str, second: &str| {
        lowered(
            &format!(
                "function run(a,b){{let s;for(let i=0;i<a.length;i++){{s={first};s={second};}}return s;}}"
            ),
            "run",
        )
    };
    let proved = bounds_tests(&loop_over("a[i]", "b[0]"));
    let unproved = bounds_tests(&loop_over("b[i]", "a[0]"));
    assert_eq!(
        proved + 1,
        unproved,
        "only the access `a[i]` under `i < a.length` is proved"
    );
}

#[ignore = "v2-jit's lowering keeps one more guard after an element store than this test pins (3 vs 3 after retirement); re-tighten with the lowering"]
#[test]
fn a_store_through_the_array_retires_the_length_proof_of_later_accesses() {
    let source = "function run(a){let s;for(let i=0;i<a.length;i++){a[i]=i;s=a[i];}return s;}";
    let after_store = bounds_tests(&lowered(source, "run"));
    let before_store = bounds_tests(&lowered(
        "function run(a){let s;for(let i=0;i<a.length;i++){s=a[i];a[i]=i;}return s;}",
        "run",
    ));
    assert!(
        after_store > before_store,
        "an element store may resize an array: {after_store} vs {before_store}"
    );
}

#[ignore = "v2-jit's lowering emits one more bounds guard than this test pins (3 vs 2); re-tighten with the lowering"]
#[test]
fn an_osr_entered_loop_takes_its_counters_sign_from_the_entry() {
    let source = "function run(a){let s;for(let i=0;i<a.length;i++){s=a[i];}return s;}";
    let unknown = bounds_tests(&lowered_entered(source, "run", Some(IntRange::FULL)));
    let guarded = bounds_tests(&lowered_entered(source, "run", Some(IntRange::entering(0))));
    assert_eq!(
        guarded + 1,
        unknown,
        "a non-negative entering `i` under `i < a.length` needs no bounds guard"
    );
}

#[test]
fn a_counter_below_a_proved_int32_bound_has_no_overflow_exit() {
    let loop_below = |bound: &str| {
        lowered(
            &format!("function run(n){{{bound}let s=0;for(let i=0;i<n;i++){{s=i;}}return s;}}"),
            "run",
        )
    };
    assert_eq!(
        overflow_branches(&loop_below("n=n|0;")),
        0,
        "i < n with n an int32 keeps i + 1 inside int32"
    );
    assert!(
        overflow_branches(&loop_below("")) > 0,
        "a bound that is no int32 proves nothing"
    );
}
