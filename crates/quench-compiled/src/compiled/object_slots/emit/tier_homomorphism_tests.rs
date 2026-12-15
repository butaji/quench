//! Tier homomorphism, u-jit projection (TOD-2177, S1.14 step 2): every staged Number row of the
//! Concrete test (`quench-runtime/tests/tier_homomorphism.rs`, which checks Concrete against an
//! ECMAScript reference) is compiled through `Emit` as a one-row Cranelift function and run on the
//! same operand states, and each run must define the same word in the same representation as
//! Concrete, or leave where Concrete leaves. Rows, states and the Concrete frame are that test's
//! (`tier_homomorphism/shared.rs`), mounted here because `Emit` is crate-private.
//!
//! A row is compiled once per pair of operand representations its states hold (an int32 register
//! is an `i32` value, a binary64 register an `f64` one, as the u-jit's register homes are), then run
//! on every state of that pair. The b-jit stencil run is not compared: it needs the stencil build
//! (`QUENCH_NO_STENCILS` unset) and an in-process stencil loader.

use quench_edge::{Held, Pinned};
use quench_runtime::staged::{NumericStage as _, Stage as _};
use quench_runtime::staged::machine::MachineScalar as _;
use crate::compiled_unit_tests::prelude::*;
use crate::compiled::object_slots::*;
use quench_emit::regions;
use quench_runtime::staged::flow::FlowStage;
use quench_runtime::staged::emitted_words;
use quench_runtime::staged::machine::{
    Binary, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Unary,
};
use quench_runtime::staged::math::FloatUnary;
use quench_runtime::staged::number_machine as numbers;
use quench_runtime::staged::region::Mutability;
use quench_runtime::staged::{Access, Domain, NumericStage, Stage, Table};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
use quench_runtime::tier_surface::PlainPropertyStorage;
use quench_runtime::vm::engine_types::NativeFieldLoad;
use quench_runtime::vm::engine_types::InheritedConstant;
use crate::compiled::object_slots::emit::Emit;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::vm::specializer::Specializer as _;

use quench_emit::codegen::ir::InstBuilder;
use crate::compiled::object_slots::emit::*;
use quench_emit::codegen::ir::AbiParam;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::{
    self as staged, Edge, Float64, Int32, NumberOperation,
};

mod shared {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../quench-runtime/tests/tier_homomorphism/shared.rs"
    ));
}

use quench_runtime::staged::numeric::RelationOperation;
use shared::{NumberWord, Outcome};
#[path = "tier_homomorphism_tests/frame.rs"]
mod frame;
#[path = "tier_homomorphism_tests/row_code.rs"]
mod row_code;
#[path = "tier_homomorphism_tests/compare.rs"]
mod compare;
pub(super) use frame::EmitNumberFrame;
use row_code::compiled_row;
use compare::{WIDEN_ALLOWANCE, kinds_index, run_compiled, stale_allowances, widen_split};


/// What the compiled row returns: it left at its miss edge, or it defined an int32 or a binary64
/// word, which it stored through its result pointer.
const LEFT: u64 = 0;
const DEFINED_INT32: u64 = 1;
const DEFINED_FLOAT64: u64 = 2;

/// Every row, every state: the Emit run of the row agrees with Concrete's (`shared::same`: the same
/// int32, the same binary64 bits with one NaN, or a leave on both), except the Widen split of the
/// rows in `WIDEN_ALLOWANCE`, each of which must still show it. Disagreements are all collected.
#[test]
fn emitted_number_rows_agree_with_concrete() {
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    let cases = shared::cases();
    let (mut rows, mut states, mut compiled, mut leaves, mut allowed) = (0, 0, 0, 0, 0);
    let mut mismatches = Vec::new();
    let mut split_rows = [false; WIDEN_ALLOWANCE.len()];
    for row in shared::rows(&mut shared::Rng::new(shared::seed()), cases) {
        rows += 1;
        let allowance = WIDEN_ALLOWANCE.iter().position(|label| *label == row.label);
        let mut code: [Option<CodeMemory>; 4] = Default::default();
        for &(left, right) in &row.states {
            let kinds = [left.domain(), right.domain()];
            let memory = code[kinds_index(kinds)]
                .get_or_insert_with(|| compiled_row(&*isa, row.operation, kinds));
            let expected = shared::run(left, right, row.operation);
            let actual = run_compiled(memory, row.operation, left, right);
            states += 1;
            leaves += usize::from(expected.is_none());
            if shared::same(expected, actual) {
                continue;
            }
            if let Some(index) = allowance.filter(|_| widen_split(expected, actual)) {
                split_rows[index] = true;
                allowed += 1;
                continue;
            }
            mismatches.push(format!(
                "{}: left {left:?} right {right:?}: Concrete {expected:?}, Emit {actual:?}",
                row.label
            ));
        }
        compiled += code.iter().flatten().count();
    }
    report_emitted_rows(rows, compiled, states, leaves, allowed, cases);
    assert_no_disagreements(&split_rows, &mismatches);
}

/// Checks the enumerated row count and reports how the emitted rows were compiled and compared.
fn report_emitted_rows(
    rows: usize,
    compiled: usize,
    states: usize,
    leaves: usize,
    allowed: usize,
    cases: usize,
) {
    assert_eq!(
        rows,
        shared::expected_row_count(),
        "the enumerated row count changed"
    );
    eprintln!(
        "tier_homomorphism (Emit): {rows} rows compiled as {compiled} functions, {states} states (seed {:#x}, {cases} random \
        per row), {leaves} of them Concrete leaves, {allowed} allowed Widen splits",
        shared::seed()
    );
}

/// Fails on any stale widening allowance or any emitted disagreement with the concrete evaluation.
fn assert_no_disagreements(split_rows: &[bool], mismatches: &[String]) {
    let stale = stale_allowances(split_rows);
    assert!(stale.is_empty(), "{stale:#?}");
    assert!(
        mismatches.is_empty(),
        "{} disagreements, first {:#?}",
        mismatches.len(),
        &mismatches[..mismatches.len().min(12)]
    );
}
