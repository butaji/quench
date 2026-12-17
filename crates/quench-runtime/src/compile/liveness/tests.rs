use super::*;
use crate::bytecode::{Body, FunctionKind, Instr};

#[test]
fn fixed_transfers_match_the_general_uses() {
    // Every op with a fixed transfer, over field values in and past the set's width and
    // every result flag combination the A field can carry.
    let values = [0, 1, 63, 64, 127, 128, 511, 512, u16::MAX >> 4];
    let mut checked = 0;
    for (index, transfer) in FIXED_TRANSFERS.iter().enumerate() {
        let op = Op::from_index(index).unwrap();
        if transfer.is_none() {
            continue;
        }
        for &a in values.iter().chain(&[
            crate::bytecode::RETURN_REGISTER,
            crate::bytecode::NUMERIC_LOCAL_TARGET,
            5 | crate::bytecode::RETURN_REGISTER,
        ]) {
            for &b in &values {
                for &c in &values {
                    let instruction = WideInstruction::new(op, a, b, c, 0);
                    let no_methods: &[MethodSite] = &[];
                    assert_eq!(
                        uses(instruction, no_methods, &[], &[]),
                        general_uses::<RegisterSet>(instruction, no_methods, &[], &[]),
                        "{op:?} {a} {b} {c}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 0);
}

#[test]
fn register_ranges_are_their_registers_bits() {
    let width = RegisterSet::BITS as u16;
    for base in (0..width + 4).chain([u16::MAX - 2, u16::MAX]) {
        for count in (0..width + 4).chain([u16::MAX - base]) {
            let expected = (0..count)
                .filter_map(|offset| base.checked_add(offset))
                .fold(RegisterSet::default(), |mask, register| {
                    mask | register_bit(Register::from_raw(register))
                });
            assert_eq!(
                RegisterSet::window(Register::from_raw(base), count),
                expected,
                "base {base} count {count}"
            );
        }
    }
}
use crate::bytecode::Op;

const NO_METHODS: &[MethodSite] = &[];

/// `Function` with each field a test does not vary at its empty value; `code`, `registers`
/// and `handlers` are given.
macro_rules! function_literal {
    ($code:expr, $registers:expr, $handlers:expr) => {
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
            declared_functions: Default::default(),
            declared_captures: Default::default(),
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
            locals: 0,
            local_atoms: vec![].into(),
            environment_atoms: vec![].into(),
            selective_capture_slots: None,
            local_registers: Vec::new().into(),
            inherited_with_scope: false,
            lexical_atoms: vec![].into(),
            name_bindings: Default::default(),
            binding_sites: vec![].into(),
            source_positions: Default::default(),
            environment_clones: vec![].into(),
            code: $code,
            wide: vec![],
            registers: $registers,
            dispatch: crate::bytecode::DispatchClass::General,
            decoded: Default::default(),
            plain_locals: Default::default(),
            caches: Default::default(),
            lazy_flags: Default::default(),
            call_plan: Default::default(),
            handlers: $handlers.into(),
            register_roots: Default::default(),
            undefined_register: None,
            parameter_registers: None,
            initial_register: Default::default(),
        }
    };
}

/// A function of `code` over `registers` registers, with `handlers`, and nothing else.
fn function_of(
    code: Vec<Instr>,
    registers: u16,
    handlers: Vec<crate::bytecode::Handler>,
) -> Function {
    function_literal!(code, registers, handlers)
}

#[test]
fn branch_roots_are_derived_from_successor_uses() {
    let function = function_of(
        vec![
            Instr::new(
                Op::LoadConst,
                0,
                0,
                0,
                0,
            ),
            Instr::new(
                Op::Jump,
                0,
                0,
                0,
                3,
            ),
            Instr::new(
                Op::Return,
                0,
                0,
                0,
                0,
            ),
            Instr::new(
                Op::Return,
                1,
                0,
                0,
                0,
            ),
        ],
        2,
        vec![],
    );
    let roots = analyze(&function, NO_METHODS, &[], &[]).unwrap();
    assert_eq!(roots[3], RegisterSet::bit(1));
    assert_eq!(roots[1], RegisterSet::bit(1));
    assert_eq!(roots[1] & RegisterSet::bit(0), 0);
}

/// A register only a catch block reads is live before every instruction its handler covers,
/// including one that overwrites it: the write is not made when that instruction throws.
#[test]
fn a_register_only_the_catch_reads_is_live_in_the_covered_code() {
    let handler = crate::bytecode::Handler {
        start: 1,
        end: 2,
        target: 3,
        slot: None,
        return_target: None,
        return_slot: None,
        with_depth: 0,
    };
    let function = function_of(
        vec![
            Instr::new(
                Op::LoadConst,
                1,
                0,
                0,
                0,
            ),
            Instr::new(
                Op::LoadConst,
                1,
                0,
                0,
                0,
            ),
            Instr::new(
                Op::Return,
                0,
                0,
                0,
                0,
            ),
            Instr::new(
                Op::Return,
                1,
                0,
                0,
                0,
            ),
        ],
        2,
        vec![handler],
    );
    let live = analyze(&function, NO_METHODS, &[], &[]).unwrap();
    assert_ne!(
        live[1] & RegisterSet::bit(1),
        0,
        "the covered write does not kill the catch's input"
    );
    assert_eq!(
        live[0] & RegisterSet::bit(1),
        0,
        "outside the covered range the write kills it"
    );
}

#[test]
fn operand_windows_root_every_pending_input() {
    for op in [
        Op::WasmStructNew,
        Op::WasmStructNewDesc,
        Op::WasmStructNewDefaultDesc,
        Op::WasmArrayNewFixed,
        Op::WasmArrayNewData,
        Op::WasmArrayNewElem,
        Op::WasmExceptionNew,
        Op::WasmAtomicAccess,
    ] {
        let instruction = Instr::new(
            op,
            0,
            1,
            3,
            0,
        );
        assert_eq!(
            uses(instruction.as_wide(), NO_METHODS, &[], &[]),
            RegisterSet::bit(1) | RegisterSet::bit(2) | RegisterSet::bit(3)
        );
        assert_eq!(definitions(instruction.as_wide(), &[]), RegisterSet::bit(0));
        assert_eq!(
            uses(
                Instr::new(
                    op,
                    0,
                    0,
                    0,
                    0
                )
                .as_wide(),
                NO_METHODS,
                &[],
                &[]
            ),
            0
        );
    }
}

#[test]
fn optional_registers_read_or_write_by_their_layout() {
    // An appended spread source is read: a collection while it iterates must still see it.
    let append = Instr::new(
        Op::AppendArray,
        1,
        crate::bytecode::encode_optional_register(Some(Register::from_raw(2))).raw(),
        1,
        0,
    );
    assert_eq!(
        uses(append.as_wide(), NO_METHODS, &[], &[]),
        RegisterSet::bit(1) | RegisterSet::bit(2)
    );
    assert_eq!(definitions(append.as_wide(), &[]), 0);
    // A store's optional register receives a copy of the stored value.
    let store = Instr::new(
        Op::StoreLocalPlain,
        1,
        crate::bytecode::encode_optional_register(Some(Register::from_raw(3))).raw(),
        0,
        0,
    );
    assert_eq!(uses(store.as_wide(), NO_METHODS, &[], &[]), RegisterSet::bit(1));
    assert_eq!(definitions(store.as_wide(), &[]), RegisterSet::bit(3));
}

#[test]
fn local_target_does_not_define_a_register() {
    let instruction = Instr::new(
        Op::Binary,
        crate::bytecode::NUMERIC_LOCAL_TARGET | 2,
        0,
        1,
        8,
    );
    assert_eq!(definitions(instruction.as_wide(), &[]), 0);
}

#[test]
fn collecting_registers_agrees_with_union_and_composition() {
    let input = [0, 63, 64, 127, 128, 511, 512, 64, u16::MAX].map(Register::from_raw);
    let expected = input.iter().fold(RegisterSet::default(), |set, &r| set | register_bit(r));
    for cut in 0..=input.len() {
        let mut mask: RegisterSet = input[..cut].iter().copied().collect();
        mask.extend(input[cut..].iter().copied());
        assert_eq!(mask, expected);
    }
}

#[test]
fn root_masks_keep_the_last_register_across_width_changes() {
    for count in [64, 65, 128, 129, ROOT_MAP_REGISTERS] {
        let last = count - 1;
        let mut f = function_of(vec![Instr::wide(0).unwrap(), Instr::wide(1).unwrap()], count, vec![]);
        f.wide = vec![
            WideInstruction::new(Op::Move, 0, last, 0, 0),
            WideInstruction::new(Op::Return, 0, 0, 0, 0),
        ];
        let masks = RegisterMasks::of(&f, NO_METHODS, &[], &[]).unwrap();
        assert_eq!(masks.get(0), Some(RegisterSet::bit(last as usize)));
        assert_eq!(masks.get(1), Some(RegisterSet::bit(0)));
        assert_eq!(masks.get(2), Some(RegisterSet::default()));
    }
}
