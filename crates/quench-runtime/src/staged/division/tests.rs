use super::*;
use crate::bytecode::{FieldBase, FieldLookup};
use crate::staged::Constant;
use crate::staged::numeric::{IncDecOperation, ToNumericOperation};
use crate::{Value, typed_ir::Type};

type Op = Operation<u64, ()>;

fn samples() -> Vec<Op> {
    let mut ops = register_samples();
    ops.extend(control_samples());
    ops.extend(field_samples());
    ops.extend(element_samples());
    ops.extend(binding_samples());
    ops
}

fn register_samples() -> Vec<Op> {
    let constant = Constant::untyped(Value::number(1.0));
    vec![
        Op::Move {
            destination: 0,
            source: 1,
        },
        Op::LoadConst {
            destination: 0,
            constant,
        },
        Op::LoadLocalPlain {
            destination: 0,
            slot: 0,
        },
        Op::StoreLocalPlain {
            source: 0,
            slot: 0,
            result: None,
        },
        Op::LogicalNot {
            destination: 0,
            source: 1,
        },
    ]
}

fn control_samples() -> Vec<Op> {
    vec![
        Op::Jump,
        Op::JumpIf {
            register: 0,
            taken: true,
        },
        Op::LoadThis { destination: 0 },
        Op::Number(NumberOperation::ToNumeric(ToNumericOperation {
            destination: 0,
            source: 1,
        })),
        Op::Number(NumberOperation::IncDec(IncDecOperation {
            destination: 0,
            source: 1,
            decrement: false,
            overflow: crate::staged::Overflow::Exit,
        })),
        Op::RequireObjectCoercible { register: 0 },
        Op::Allocate {
            destination: 0,
            allocation: crate::staged::Allocation::Empty,
            proof: (),
        },
        Op::Safepoint { proof: () },
    ]
}

fn field_samples() -> Vec<Op> {
    vec![
        Op::GetField {
            base: FieldBase(FieldBase::NESTED),
            lookup: FieldLookup::Site(0),
            destination: 0,
        },
        Op::SetField {
            value: 0,
            base: None,
            atom: 0,
            site: 0,
            strict: false,
        },
        Op::StoreField {
            base: None,
            value: 0,
            fact: Type::ANY,
            atom: 0,
            site: 0,
        },
        Op::FieldGetHost {
            object: 0,
            atom: 0,
            site: 0,
        },
        Op::FieldAdd {
            object: 0,
            atom: 0,
            site: 0,
            value: 1,
        },
    ]
}

fn element_samples() -> Vec<Op> {
    vec![
        Op::Delete {
            destination: 2,
            base: 0,
            key: 1,
            strict: false,
        },
        Op::IndexGetHost { base: 0, key: 1 },
        Op::ElementRead {
            base: 0,
            key: crate::bytecode::Operand::register(1),
            destination: 0,
        },
        Op::ElementWrite {
            value: 0,
            base: 1,
            key: 2,
            strict: false,
        },
        Op::IndexWrite {
            index: 0,
            value: 0,
            proof: (),
        },
        Op::IndexSetHelper {
            base: 0,
            key: 1,
            value: 2,
            proof: (),
        },
    ]
}

fn binding_samples() -> Vec<Op> {
    vec![
        Op::LoadName {
            destination: 0,
            atom: 0,
            site: 0,
            receiver: None,
            proof: (),
        },
        Op::GlobalLexicalLoad {
            destination: 0,
            declaration: 0,
            site: 0,
        },
        Op::GlobalLexicalStore {
            source: 0,
            declaration: 0,
            site: 0,
            initialize: false,
        },
        Op::FieldStoreMiss {
            object: 0,
            atom: 0,
            site: 0,
            value: 1,
            proof: (),
        },
    ]
}

/// Every staged operation has a division, with unique operand names; `operand_times`
/// matches each variant, so the compiler keeps this total for new operations.
#[test]
fn every_staged_operation_has_a_total_division() {
    for operation in samples() {
        let times = operation.operand_times();
        assert!(!times.is_empty());
        let mut names: Vec<_> = times.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), times.len(), "operand names are unique");
    }
}

#[test]
fn only_stage_words_are_dynamic_and_offline_folds_no_stable_operand() {
    let store = Op::StoreField {
        base: None,
        value: 7,
        fact: Type::ANY,
        atom: 0,
        site: 0,
    }
    .operand_times();
    assert!(!folded(&store, Division::Offline).any(|name| name == "fact"));
    assert!(folded(&store, Division::Online).any(|name| name == "fact"));
    assert!(!folded(&store, Division::Online).any(|name| name == "value"));
}

#[test]
fn a_global_binding_folds_by_its_time() {
    let held = GlobalBinding::Held {
        value: Value::UNDEFINED,
        ty: Type::ANY,
    };
    assert!(!Division::Offline.folds(held.time()));
    assert!(Division::Frozen.folds(held.time()));
    assert!(Division::Offline.folds(GlobalBinding::Constant(Value::UNDEFINED).time()));
    assert!(!Division::Online.folds(GlobalBinding::Dynamic.time()));
}
