use super::*;
use crate::bytecode::SourceOffset;

#[test]
fn producers_return_through_a_shared_return_inside_one_region() {
    let code = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(Op::JumpFalse, 0, 0, 0, 3),
        Instr::new(
            Op::Binary,
            3,
            Operand::register(1).0,
            Operand::register(2).0,
            BinaryOperator::Addition as u32,
        ),
        Instr::new(Op::Return, 3, 0, 0, 0),
    ];
    let mut program = Engine::specialize_unspecialized("", "rewrite-return.js").unwrap();
    let function = &mut program.functions[0];
    function.code = code.clone();
    return_through_shared_returns(function);
    assert!(function.code[2].returns_from_frame());
    assert_eq!(function.code[3].op(), Op::Return);
    function.code = code;
    function.parameter_end_pc = 3;
    return_through_shared_returns(function);
    assert!(!function.code[2].returns_from_frame());
}

fn rewrite_fixture(code: Vec<Instr>, registers: u16) -> Vec<Instr> {
    let mut program = Engine::specialize_unspecialized("", "rewrite-liveness.js").unwrap();
    let function = &mut program.functions[0];
    function.code = code;
    function.registers = registers;
    rewrite_once(
        function,
        &[] as &[MethodSiteSpec],
        &mut SiteTable::default(),
        &[],
        &mut None,
        &mut CompileScratch::default(),
    );
    remove_nops(function, &mut None, &mut CompileScratch::default());
    std::mem::take(&mut function.code)
}

fn assert_rewrite_preserves_code(code: Vec<Instr>, registers: u16) {
    let actual = rewrite_fixture(code.clone(), registers);
    assert_eq!(actual.len(), code.len());
    for (actual, expected) in actual.into_iter().zip(code) {
        assert_eq!(
            (
                actual.op(),
                actual.a(),
                actual.b(),
                actual.c(),
                actual.imm()
            ),
            (
                expected.op(),
                expected.a(),
                expected.b(),
                expected.c(),
                expected.imm()
            ),
        );
    }
}

#[test]
fn producer_move_preserves_a_result_read_on_a_backward_edge() {
    let code = vec![
        Instr::new(Op::Jump, 0, 0, 0, 2),
        Instr::new(Op::Return, 3, 0, 0, 0),
        Instr::new(Op::LoadLocal, 3, 0, 0, 0),
        Instr::new(Op::Move, 4, 3, 0, 0),
        Instr::new(Op::Jump, 0, 0, 0, 1),
    ];
    assert_rewrite_preserves_code(code, 5);
}

#[test]
fn binary_branch_discards_a_result_only_when_dead_on_every_successor() {
    let binary = Instr::new(
        Op::Binary,
        3,
        Operand::register(0).0,
        Operand::register(1).0,
        BinaryOperator::StrictEquality as u32,
    );
    let branch = Instr::new(Op::JumpFalse, 3, 0, 0, 3);
    let returned = Instr::new(Op::Return, 2, 0, 0, 0);
    let live_branch = vec![binary, branch, returned, Instr::new(Op::Return, 3, 0, 0, 0)];
    assert_rewrite_preserves_code(live_branch, 4);
    let dead_branch = vec![binary, branch, returned, returned];
    let fused = rewrite_fixture(dead_branch.clone(), 4);
    assert_eq!(fused[0].op(), Op::JumpBinaryFalse);
    assert_eq!(fused[0].jump_target(), 2);
    assert_eq!(fused.len(), dead_branch.len() - 1);
    assert_rewrite_preserves_code(dead_branch, super::super::liveness::ROOT_MAP_REGISTERS + 1);
}

#[test]
fn constant_fusion_keeps_a_register_read_after_the_binary() {
    let code = vec![
        Instr::new(Op::LoadConst, 3, 0, 0, 0),
        Instr::new(
            Op::Binary,
            4,
            Operand::register(3).0,
            Operand::register(1).0,
            BinaryOperator::StrictEquality as u32,
        ),
        Instr::new(Op::Return, 3, 0, 0, 0),
    ];
    assert_rewrite_preserves_code(code, 5);
}

#[test]
fn role_constants_name_the_rows_they_derive() {
    assert_eq!(NOP, Op::Nop);
    assert_eq!(MOVE, Op::Move);
    assert_eq!(RETURN, Op::Return);
    assert_eq!(JUMP, Op::Jump);
    assert_eq!(JUMP_BINARY_FALSE, Op::JumpBinaryFalse);
    assert_eq!(SUPER_CONST_ARRAY_OBJECT2, Op::SuperConstArrayObject2);
    assert_eq!(
        CONST_ARRAY_OBJECT2,
        [Op::MakeConstArray, Op::Binary, Op::Binary, Op::MakeObject2]
    );
    assert_eq!(NEGATED_JUMPS[Op::JumpTrue as usize], Some(Op::JumpFalse));
    assert_eq!(NEGATED_JUMPS[Op::JumpFalse as usize], Some(Op::JumpTrue));
    assert_eq!(NEGATED_JUMPS[Op::Jump as usize], None);
    assert_eq!(
        STRICT_VARIANTS[Op::SetField as usize],
        Some(Op::SetFieldStrict)
    );
    assert_eq!(
        STRICT_VARIANTS[Op::SetThisField as usize],
        Some(Op::SetThisFieldStrict)
    );
    assert_eq!(STRICT_VARIANTS[Op::Move as usize], None);
}

fn recipes(first: Op, second: Op) -> Vec<Recipe> {
    rules_for(first, second).iter().copied().collect()
}

#[test]
fn derived_rules_follow_row_properties_in_recipe_order() {
    // A constant producer fuses into any op with operand B and C slots, left before right.
    for second in [
        Op::Binary,
        Op::NumericAdd,
        Op::NumericMultiply,
        Op::JumpBinaryFalse,
    ] {
        assert!(matches!(
            recipes(Op::LoadConst, second).as_slice(),
            [Recipe::ConstantLeft, Recipe::ConstantRight]
        ));
    }
    // A `GetIndex` has index operands, not operands, so no constant reaches it.
    assert!(recipes(Op::LoadConst, Op::GetIndex).is_empty());
    assert!(matches!(
        recipes(Op::LoadLocal, Op::GetField).as_slice(),
        [Recipe::LocalField]
    ));
    assert!(matches!(
        recipes(Op::LoadLocalPlain, Op::GetField).as_slice(),
        [Recipe::LocalField]
    ));
    assert!(recipes(Op::LoadEnvLocal, Op::GetField).is_empty());
    assert!(matches!(
        recipes(Op::Binary, Op::Move).as_slice(),
        [Recipe::ProducerMove]
    ));
    assert!(matches!(
        recipes(Op::Binary, Op::Return).as_slice(),
        [Recipe::ReturnResult]
    ));
    // An untagged first op keeps its pair with a local load.
    assert!(recipes(Op::Nop, Op::LoadLocal).is_empty());
}

#[test]
fn derived_rules_fuse_locals_branches_and_field_sinks_only_in_their_rows() {
    // A frame local store fuses into a frame local load of the same slot, plain or not. Env stores and
    // env loads name another slot space, so they keep their pair.
    assert!(matches!(
        recipes(Op::StoreLocal, Op::LoadLocal).as_slice(),
        [Recipe::StoreLoadLocal]
    ));
    assert!(matches!(
        recipes(Op::StoreLocalPlain, Op::LoadLocalPlain).as_slice(),
        [Recipe::StoreLoadLocal]
    ));
    assert!(matches!(
        recipes(Op::StoreLocal, Op::LoadLocalPlain).as_slice(),
        [Recipe::StoreLoadLocal]
    ));
    assert!(recipes(Op::StoreEnvLocal, Op::LoadLocal).is_empty());
    assert!(recipes(Op::StoreLocal, Op::LoadEnvLocal).is_empty());
    // A binary result fuses into a false jump only: `JumpTrue` jumps on the other test, and the
    // arithmetic rows name their operator in another immediate role.
    assert!(matches!(
        recipes(Op::Binary, Op::JumpFalse).as_slice(),
        [Recipe::BinaryJumpFalse]
    ));
    assert!(recipes(Op::Binary, Op::JumpTrue).is_empty());
    assert!(recipes(Op::NumericAdd, Op::JumpFalse).is_empty());
    // A field read's result fuses into a `this` write's sink. `SetThisFieldStrict` is untagged.
    assert!(matches!(
        recipes(Op::GetField, Op::SetThisField).as_slice(),
        [Recipe::GetSetThis]
    ));
    assert!(recipes(Op::GetField, Op::SetThisFieldStrict).is_empty());
    assert!(recipes(Op::Binary, Op::SetThisField).is_empty());
}

#[test]
fn source_positions_follow_compaction_and_skip_removed_instructions() {
    let mut code = vec![Instr::new(Op::Return, 0, 0, 0, 0); 2];
    let old_code = vec![
        Instr::new(Op::Binary, 0, 0, 0, 0),
        Instr::new(Op::Return, 0, 0, 0, 0),
        Instr::new(Op::Nop, 0, 0, 0, 0),
        Instr::new(Op::Return, 0, 0, 0, 0),
    ];
    let mut source_positions: crate::bytecode::SourcePositions = vec![
        SourceOffset { pc: 0, offset: 0 },
        SourceOffset { pc: 1, offset: 4 },
        SourceOffset { pc: 2, offset: 8 },
    ]
    .into_iter()
    .collect();
    let map = [0, 0, 1, 1, 2];
    let mut parameter_end_pc = 0;
    let mut handlers = vec![];
    let mut binding_sites = vec![];

    relocate(
        &mut code,
        &mut [],
        &map,
        &mut handlers,
        &mut parameter_end_pc,
        &mut binding_sites,
        &mut source_positions,
        &old_code,
    );

    assert_eq!(
        source_positions.iter().collect::<Vec<_>>(),
        vec![
            SourceOffset { pc: 0, offset: 0 },
            SourceOffset { pc: 1, offset: 4 },
        ]
    );
}

#[test]
fn wide_call_source_anchors_survive_later_argument_move_removal() {
    let wide = [WideInstruction::new(Op::Call, 0, 0, 0, 0)];
    let load = Instr::new(Op::LoadConst, 0, 0, 0, 0);
    let call = Instr::wide(0).unwrap();
    let mut positions = vec![
        SourceOffset { pc: 0, offset: 73 },
        SourceOffset { pc: 1, offset: 68 },
        SourceOffset { pc: 2, offset: 68 },
    ]
    .into_iter()
    .collect();
    let first = [load, Instr::new(Op::Move, 0, 0, 0, 0), call];
    relocate_source_positions(3, &mut positions, &first, &wide, &[0, 1, 2, 3]);
    assert_eq!(positions.last().unwrap().pc, 2);
    let second = [load, Instr::new(Op::Nop, 0, 0, 0, 0), call];
    relocate_source_positions(2, &mut positions, &second, &wide, &[0, 1, 1, 2]);
    assert_eq!(
        positions.iter().collect::<Vec<_>>(),
        vec![
            SourceOffset { pc: 0, offset: 73 },
            SourceOffset { pc: 1, offset: 68 },
        ]
    );
}
