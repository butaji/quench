use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::facts::lengths::Relations;
use quench_runtime::bytecode::{
    Constant, ControlFlowLayout, Operand, OperandKind, Register, WideInstruction,
};
use quench_runtime::staged::Operation;
use quench_runtime::typed_ir::Type;
use std::num::NonZeroUsize;
use crate::compiled::facts::lattice::*;
use crate::compiled::facts::flow::*;
use crate::compiled::facts::observed::*;
use crate::compiled::facts::immediates::{constant_number, constant_type, immediate};
use crate::compiled::facts::run::{Point, Seeds, Text, analyze_text};

use crate::compiled::facts::*;
#[path = "tests/overflow_proofs.rs"]
mod overflow_proofs;

#[test]
#[test]
fn a_register_below_another_is_a_relation_that_dies_with_either_write_and_survives_a_call() {
    use quench_runtime::vm::operations::NumberRelation;
    let (index, bound, copy) = (Register::from_raw(0), Register::from_raw(1), Register::from_raw(2));
    let mut relations = Relations::new(3);
    relations.bound(
        NumberRelation::LessThan,
        [Operand::register(index), Operand::register(bound)],
    );
    assert_eq!(relations.under[index.index()], Some(bound));
    relations.copy(copy, index);
    assert_copy_is_below_same_bound(&relations, copy, bound);
    relations.clear();
    assert_eq!(
        relations.under[index.index()],
        Some(bound),
        "a bound on a value outlives what changes a length"
    );
    relations.kill(bound);
    assert!(
        relations.under.iter().all(Option::is_none),
        "the bound's write retires every relation to it"
    );
    assert_reversed_bound_restores_relation(&mut relations, index, bound);
}

fn assert_copy_is_below_same_bound(relations: &Relations, copy: Register, bound: Register) {
    assert_eq!(
        relations.under[copy.index()],
        Some(bound),
        "a copy of an index is below the same bound"
    );
}

fn assert_reversed_bound_restores_relation(relations: &mut Relations, index: Register, bound: Register) {
    use quench_runtime::vm::operations::NumberRelation;
    relations.bound(
        NumberRelation::GreaterThan,
        [Operand::register(bound), Operand::register(index)],
    );
    assert_eq!(
        relations.under[index.index()],
        Some(bound),
        "`bound > index` bounds the same register"
    );
    relations.kill(index);
    assert!(relations.under[index.index()].is_none());
}
