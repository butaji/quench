use super::*;

#[test]
fn wide_jump_targets_are_protected_and_relocated() {
    for op in [Op::Jump, Op::JumpTrue, Op::JumpFalse] {
        let mut wide = vec![WideInstruction::new(op, 0, 0, 0, 3)];
        let old = vec![
            Instr::wide(0).unwrap(),
            Instr::new(Op::Nop, 0, 0, 0, 0),
            Instr::new(Op::Return, 0, 0, 0, 0),
            Instr::new(Op::Return, 0, 0, 0, 0),
        ];
        assert!(protected_positions(&old, &wide, &[], 0, &[]).contains(3));
        let mut code = vec![old[0], old[2], old[3]];
        let mut parameter_end = 0;
        relocate(
            &mut code,
            &mut wide,
            &[0, 1, 1, 2, 3],
            &mut [],
            &mut parameter_end,
            &mut [],
            &mut Default::default(),
            &old,
        );
        assert_eq!(wide[0].jump_target(), 2);
    }
}

#[test]
fn wide_control_flow_keeps_producer_moves_inside_their_basic_block() {
    let mut program = Engine::specialize_unspecialized("", "wide-control-flow.js").unwrap();
    let function = &mut program.functions[0];
    function.registers = 6;
    function.wide = vec![WideInstruction::new(Op::JumpTrue, 0, 0, 0, 3)];
    function.code = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::wide(0).unwrap(),
        Instr::new(Op::Move, 5, 3, 0, 0),
        Instr::new(Op::Return, 5, 0, 0, 0),
    ];
    assert!(!coalesce_distant_producer_moves(
        function,
        &[] as &[MethodSiteSpec],
        &[],
        &[],
        &mut None,
        &mut CompileScratch::default()
    ));
    assert_eq!(function.code[0].result_register(), 3);
    assert_eq!(function.code[2].op(), Op::Move);
}

#[test]
fn constant_fusion_falls_back_when_tagged_operand_cannot_fit() {
    let index = (0..=u32::from(u16::MAX))
        .find(|&index| {
            Operand::constant(index)
                .is_some_and(|operand| Instr::try_new(Op::Binary, 0, operand.0, 1, 0).is_none())
        })
        .unwrap();
    let load = Instr::new(Op::LoadConst, 0, 0, 0, index);
    let left = Instr::new(Op::Binary, 2, 0, 1, 0);
    let right = Instr::new(Op::Binary, 2, 1, 0, 0);
    let both = Instr::new(Op::Binary, 2, 0, 0, 0);
    for (recipe, binary) in [
        (Recipe::ConstantLeft, left),
        (Recipe::ConstantRight, right),
        (Recipe::ConstantLeft, both),
    ] {
        assert!(apply_recipe(recipe, load, binary, &mut SiteTable::default()).is_none());
    }
    let boundary = Instr::new(Op::LoadConst, 0, 0, 0, index - 1);
    assert!(
        apply_recipe(
            Recipe::ConstantLeft,
            boundary,
            left,
            &mut SiteTable::default()
        )
        .is_some()
    );
    assert!(
        apply_recipe(
            Recipe::ConstantRight,
            boundary,
            right,
            &mut SiteTable::default()
        )
        .is_some()
    );
}

#[test]
fn rejects_rewrite_that_discards_heap_write() {
    let first = Instr::new(Op::SetField, 0, 1, 0, 0);
    let second = Instr::new(Op::Move, 2, 3, 0, 0);
    assert!(sound_replacement(first, second, second).is_none());
}

#[test]
fn fuses_binary_condition_only_when_branch_consumes_result() {
    let binary = Instr::new(
        Op::Binary,
        7,
        Operand::register(2).0,
        Operand::constant(3).unwrap().0,
        6,
    );
    let branch = Instr::new(Op::JumpFalse, 7, 0, 0, 41);
    let fused = apply_recipe(
        Recipe::BinaryJumpFalse,
        binary,
        branch,
        &mut SiteTable::default(),
    )
    .unwrap();
    assert_eq!(fused.op(), Op::JumpBinaryFalse);
    assert_eq!(
        (fused.a(), fused.b(), fused.c(), fused.imm()),
        (6, binary.b(), binary.c(), 41)
    );

    let other = Instr::new(Op::JumpFalse, 8, 0, 0, 41);
    assert!(
        apply_recipe(
            Recipe::BinaryJumpFalse,
            binary,
            other,
            &mut SiteTable::default()
        )
        .is_none()
    );
}

fn branch_ops(code: &[Instr]) -> Vec<(Op, u16, u32)> {
    code.iter()
        .map(|instruction| (instruction.op(), instruction.a(), instruction.imm()))
        .collect()
}

#[test]
fn inverts_a_branch_only_over_an_unreachable_forward_jump() {
    let mut program = Engine::specialize_unspecialized("", "invert-branch.js").unwrap();
    let function = &mut program.functions[0];
    let move_ = Instr::new(Op::Move, 1, 0, 0, 0);
    function.code = vec![
        Instr::new(Op::JumpTrue, 0, 0, 0, 2),
        Instr::new(Op::Jump, 0, 0, 0, 4),
        move_,
        Instr::new(Op::JumpFalse, 0, 0, 0, 5),
        Instr::new(Op::Jump, 0, 0, 0, 0),
        move_,
    ];
    invert_branches_over_jumps(function);
    assert_eq!(
        branch_ops(&function.code),
        [
            (Op::JumpFalse, 0, 4),
            (Op::Nop, 0, 0),
            (Op::Move, 1, 0),
            // The skipped jump is a back edge, so the branch keeps it.
            (Op::JumpFalse, 0, 5),
            (Op::Jump, 0, 0),
            (Op::Move, 1, 0),
        ]
    );
    shared_jump_stays(function);
}

/// A jump some other branch also reaches stays, so its branch is not inverted over it.
fn shared_jump_stays(function: &mut crate::bytecode::Function) {
    let move_ = Instr::new(Op::Move, 1, 0, 0, 0);
    function.code = vec![
        Instr::new(Op::JumpFalse, 0, 0, 0, 2),
        Instr::new(Op::Jump, 0, 0, 0, 3),
        Instr::new(Op::JumpTrue, 0, 0, 0, 1),
        move_,
    ];
    let before = branch_ops(&function.code);
    invert_branches_over_jumps(function);
    assert_eq!(branch_ops(&function.code), before);
}

/// `storage` lists promoted locals' registers in local order, the first `params` of them parameters.
fn coalesce_fixture(
    code: Vec<Instr>,
    registers: u16,
    storage: &[Register],
    params: u16,
) -> Vec<(Op, Register)> {
    let mut program = Engine::specialize_unspecialized("", "rewrite-coalesce.js").unwrap();
    let function = &mut program.functions[0];
    function.code = code;
    function.registers = registers;
    function.params = params;
    function.regs.local_registers = storage
        .iter()
        .enumerate()
        .map(|(local, &register)| crate::bytecode::LocalRegister {
            local: local as u16,
            register,
        })
        .collect();
    while coalesce_distant_producer_moves(
        function,
        &[] as &[MethodSiteSpec],
        &[],
        &[],
        &mut None,
        &mut CompileScratch::default(),
    ) {}
    function
        .code
        .iter()
        .map(|instruction| (instruction.op(), instruction.a()))
        .collect()
}

fn sum_and_return(left: Register, right: Register, result: Register) -> [Instr; 2] {
    [
        Instr::new(
            Op::Binary,
            result,
            Operand::register(left).0,
            Operand::register(right).0,
            BinaryOperator::Addition as u32,
        ),
        Instr::new(Op::Return, result, 0, 0, 0),
    ]
}

#[test]
fn coalesces_producers_into_later_overlapping_moves() {
    let mut code = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::LoadConst, 4, 0, 0, 0),
        Instr::new(Op::Move, 5, 3, 0, 0),
        Instr::new(Op::Move, 6, 4, 0, 0),
    ];
    code.extend(sum_and_return(5, 6, 7));
    assert_eq!(
        coalesce_fixture(code, 8, &[], 0),
        [
            (Op::LoadConst, 5),
            (Op::LoadConst, 6),
            (Op::Nop, 0),
            (Op::Nop, 0),
            (Op::Binary, 7),
            (Op::Return, 7),
        ]
    );
}

#[test]
fn keeps_moves_whose_span_or_registers_forbid_an_early_write() {
    let destination_read_in_span = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::Move, 4, 5, 0, 0),
        Instr::new(Op::Move, 5, 3, 0, 0),
    ];
    let mut source_live_after = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::LoadConst, 6, 0, 0, 0),
        Instr::new(Op::Move, 5, 3, 0, 0),
    ];
    source_live_after.extend(sum_and_return(5, 3, 7));
    let mut promoted_destination = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::LoadConst, 6, 0, 0, 0),
        Instr::new(Op::Move, 5, 3, 0, 0),
    ];
    promoted_destination.extend(sum_and_return(5, 6, 7));
    for (code, storage) in [
        (destination_read_in_span, &[][..]),
        (source_live_after, &[][..]),
        (promoted_destination, &[5][..]),
    ] {
        let params = storage.len() as u16;
        let expected = code
            .iter()
            .map(|instruction| (instruction.op(), instruction.a()))
            .collect::<Vec<_>>();
        assert_eq!(coalesce_fixture(code, 8, storage, params), expected);
    }
}

#[test]
fn retargets_producers_to_promoted_locals_that_are_no_parameters() {
    let mut code = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::LoadConst, 6, 0, 0, 0),
        Instr::new(Op::Move, 5, 3, 0, 0),
    ];
    code.extend(sum_and_return(5, 6, 7));
    assert_eq!(
        coalesce_fixture(code, 8, &[5], 0),
        [
            (Op::LoadConst, 5),
            (Op::LoadConst, 6),
            (Op::Nop, 0),
            (Op::Binary, 7),
            (Op::Return, 7),
        ]
    );
}

mod rest;
