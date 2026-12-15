use super::*;
use quench_runtime::Engine;

/// The kinds each arithmetic or comparison site of `run` recorded after `source` ran.
fn recorded(source: &str) -> Vec<OperandKinds> {
    let program = Engine::specialize(source, "operand-feedback.js").unwrap();
    let function = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "run")
        })
        .unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    let count = program.function(function).instructions().count();
    let sites: Vec<usize> = program
        .function(function)
        .instructions()
        .enumerate()
        .filter(|(_, instruction)| has_operand_feedback(instruction.op()))
        .map(|(pc, _)| pc)
        .collect();
    assert!(
        !sites.is_empty(),
        "the function has arithmetic or comparison sites"
    );
    let specializations =
        vm.region_operand_specializations(ProgramId::MAIN, function as u32, 0..=count.saturating_sub(1));
    sites
        .into_iter()
        .map(|pc| OperandKinds::of_specialization(&specializations[pc]))
        .collect::<Option<Vec<_>>>()
        .expect("every operand fact of the sites fits the feedback byte")
}

const DRIVER: &str = "let r = 0; for (let k = 0; k < 64; k++) r = run(50, ARGUMENT); print(r);";

fn run_with(body: &str, argument: &str) -> Vec<OperandKinds> {
    recorded(&format!(
        "function run(n, x) {{ {body} }} {}",
        DRIVER.replace("ARGUMENT", argument)
    ))
}

/// A site that only ever met int32s records nothing: its first miss never came.
#[test]
fn an_int32_site_records_nothing() {
    let kinds = run_with(
        "let s = 0; for (let i = 0; i < n; i++) { s = s + i; } return s;",
        "1",
    );
    assert!(
        kinds
            .iter()
            .all(|kinds| kinds.class() <= OperandClass::Int32),
        "{kinds:?}"
    );
}

/// An int32 and a double operand make the site a Number site, and nothing more.
#[test]
fn a_double_operand_makes_a_number_site() {
    let kinds = run_with(
        "let s = 0; for (let i = 0; i < n; i++) { s = s + x; } return s;",
        "0.5",
    );
    assert!(
        kinds
            .iter()
            .any(|kinds| kinds.class() == OperandClass::Number
                && kinds.contains(OperandKinds::DOUBLE)),
        "{kinds:?}"
    );
    assert!(
        kinds
            .iter()
            .all(|kinds| kinds.class() <= OperandClass::Number),
        "{kinds:?}"
    );
}

/// A concatenation makes the site generic and names the string.
#[test]
fn a_string_operand_makes_a_generic_site() {
    let kinds = run_with(
        "let s = ''; for (let i = 0; i < n; i++) { s = s + x; } return s;",
        "'ab'",
    );
    assert!(
        kinds
            .iter()
            .any(|kinds| kinds.class() == OperandClass::Any && kinds.has_string()),
        "{kinds:?}"
    );
}

/// Two int32s whose int32 result leaves the int32 range (an overflowing sum, which the
/// handler completes itself) widen the site without a double operand.
#[test]
fn an_int32_overflow_widens_the_site() {
    let kinds = run_with(
        "let s = 1; for (let i = 0; i < n; i++) { s = s + x; } return s;",
        "2147483647",
    );
    assert!(
        kinds
            .iter()
            .any(|kinds| kinds.contains(OperandKinds::WIDENED)
                && kinds.class() == OperandClass::Number),
        "{kinds:?}"
    );
}

/// A remainder by zero declines the int32 step of two int32s and widens the site likewise.
#[test]
fn an_int32_remainder_by_zero_widens_the_site() {
    let kinds = run_with(
        "let s = 7; for (let i = 0; i < n; i++) { s = s % x; } return s;",
        "0",
    );
    assert!(
        kinds
            .iter()
            .any(|kinds| kinds.contains(OperandKinds::WIDENED)
                && kinds.class() == OperandClass::Number),
        "{kinds:?}"
    );
}

/// A comparison against a double records it through its out-of-line handler.
#[test]
fn a_double_comparison_records_its_operands() {
    let kinds = run_with(
        "let c = 0; for (let i = 0; i < n; i++) { if (i < x) { c = c + 1; } } return c;",
        "10.5",
    );
    assert!(
        kinds
            .iter()
            .any(|kinds| kinds.contains(OperandKinds::DOUBLE)),
        "{kinds:?}"
    );
}

#[test]
fn operand_kinds_are_a_bounded_lattice() {
    quench_rows::lattice::assert_laws(&[
        OperandKinds::NONE,
        OperandKinds::INT32,
        OperandKinds::DOUBLE,
        OperandKinds::STRING,
        OperandKinds::DENSE,
    ]);
}
