use super::*;
use crate::bytecode::{Body, FunctionKind, NUMERIC_LOCAL_TARGET};

#[test]
fn local_update_fusion_is_a_data_rule() {
    let code = [
        Instr::new(Op::LoadLocal, 2, 0, 0, 4),
        Instr::new(Op::IncDec, 3, 2, 0, 0),
        Instr::new(Op::StoreLocal, 3, 0, 0, 4),
    ];
    assert_eq!(
        local_inc_store(&code),
        Some(NumericLocalStoreTarget {
            register: Register::from_raw(3),
            decrement: false,
        })
    );
    let mut mismatch = code;
    mismatch[2].set_a(2);
    assert_eq!(local_inc_store(&mismatch), None);
    // Nonmatching opcodes do not have the update operand layout. Their
    // fields must never be decoded as if the pattern had matched.
    for non_update in [Op::Binary, Op::StoreLocal, Op::Return] {
        let mut mismatch = code;
        mismatch[1] = Instr::new(non_update, 0, 0, 0, 0);
        assert_eq!(local_inc_store(&mismatch), None);
    }
}

/// A numeric-dispatch `Function` running `$code`, every field named as in `one_function!`.
macro_rules! numeric_function {
    ($code:expr) => {
        Function {
            parent: None,
            name: None,
            inferred_name: None,
            kind: FunctionKind::Ordinary(Body::Plain),
            self_binding_slot: None,
            source_span: None,
            params: 0,
            length: 0,
            parameter_end_pc: 0,
            parameter_atoms: vec![].into(),
            rare: None,
            rest: false,
            constant_fields: Default::default(),
            super_home_atom: None,
            parameter_eval_arguments_error: false,
            unaliased_arguments: false,
            rest_alias: false,
            prototype_unobservable: false,
            arguments_slot: None,
            simple_parameters: true,
            strict: false,
            locals: 4,
            local_atoms: vec![].into(),
            environment_atoms: vec![].into(),
            selective_capture_slots: None,
            declared_functions: Default::default(),
            declared_captures: Default::default(),
            local_registers: Vec::new().into(),
            inherited_with_scope: false,
            lexical_atoms: vec![].into(),
            name_bindings: Default::default(),
            binding_sites: vec![].into(),
            source_positions: Default::default(),
            environment_clones: vec![].into(),
            code: $code,
            wide: vec![],
            registers: 3,
            dispatch: crate::bytecode::DispatchClass::Numeric,
            decoded: Default::default(),
            plain_locals: Default::default(),
            caches: Default::default(),
            lazy_flags: Default::default(),
            call_plan: Default::default(),
            handlers: vec![].into(),
            register_roots: Default::default(),
            undefined_register: None,
            parameter_registers: None,
            initial_register: Default::default(),
        }
    };
}

fn compact_and_remove_nops(function: &mut Function, live: &[RegisterSet]) {
    compact_binary_stores(function, live, NUMERIC_COMPACT_RULES, TRIPLE_COMPACT_RULES);
    crate::compile::rewrite::remove_nops(
        function,
        &mut None,
        &mut crate::compile::CompileScratch::default(),
    );
}

#[test]
fn binary_store_compaction_requires_a_dead_temporary() {
    let code = [
        Instr::new(Op::Binary, 2, 0, 1, 8),
        Instr::new(Op::StoreLocal, 2, 0, 0, 3),
        Instr::new(Op::Return, 0, 0, 0, 0),
    ];
    let mut dead = numeric_function!(code.to_vec());
    compact_and_remove_nops(&mut dead, &[RegisterSet::default(); 4]);
    assert_eq!(dead.code.len(), 2);
    assert_eq!(dead.code[0].a(), NUMERIC_LOCAL_TARGET | 3);

    let mut live = numeric_function!(code.to_vec());
    compact_and_remove_nops(
        &mut live,
        &[
            RegisterSet::default(),
            RegisterSet::default(),
            crate::compile::liveness::register_bit(Register::from_raw(2)),
            RegisterSet::default(),
        ],
    );
    assert_eq!(live.code.len(), 3);
}

#[test]
fn local_index_compaction_requires_both_temporaries_dead() {
    let code = [
        Instr::new(Op::LoadLocal, 0, 0, 0, 2),
        Instr::new(Op::LoadLocal, 1, 0, 0, 3),
        Instr::new(Op::GetIndex, 2, 0, 1, 0),
        Instr::new(Op::Return, 2, 0, 0, 0),
    ];
    let mut dead = numeric_function!(code.to_vec());
    compact_and_remove_nops(
        &mut dead,
        &[
            RegisterSet::default(),
            RegisterSet::default(),
            RegisterSet::default(),
            crate::compile::liveness::register_bit(Register::from_raw(2)),
            RegisterSet::default(),
        ],
    );
    assert_eq!(dead.code.len(), 2);
    assert_eq!(crate::bytecode::Operand(dead.code[0].b()).tag(), 3);
    assert_eq!(crate::bytecode::Operand(dead.code[0].c()).tag(), 3);

    let mut live = numeric_function!(code.to_vec());
    compact_and_remove_nops(
        &mut live,
        &[
            RegisterSet::default(),
            RegisterSet::default(),
            RegisterSet::default(),
            crate::compile::liveness::register_bit(Register::from_raw(0))
                | crate::compile::liveness::register_bit(Register::from_raw(2)),
            RegisterSet::default(),
        ],
    );
    assert_eq!(live.code.len(), 4);
}
