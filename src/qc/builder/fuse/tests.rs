use super::compact;
use crate::op::{Ins, Op};
use crate::proto::{Proto, VarKind, VarNote};

fn ins(op: Op, a: u8, b: u16, c: u16, d: i16) -> Ins {
    Ins::new(op, a, b, c, d as u16)
}

fn target(pc: usize, i: Ins) -> usize {
    (pc + 1).wrapping_add_signed(i.sd())
}

#[test]
fn jump_target_at_second_instruction_blocks_pairing() {
    let mut p = Proto {
        code: vec![
            ins(Op::Move, 0, 1, 0, 0),
            ins(Op::Move, 1, 2, 0, 0),
            ins(Op::Jmp, 0, 0, 0, -2),
        ],
        lines: vec![4, 4, 5],
        ..Proto::default()
    };

    compact(&mut p);

    assert_eq!(p.code.len(), 3);
    assert_eq!(Op::from_u8(p.code[0].code()), Some(Op::Move));
    assert_eq!(Op::from_u8(p.code[1].code()), Some(Op::Move));
    assert_eq!(target(2, p.code[2]), 1);
}

#[test]
fn forward_jump_relocates_past_fused_pair() {
    let mut p = Proto {
        code: vec![
            ins(Op::Jmp, 0, 0, 0, 2),
            ins(Op::Move, 0, 3, 0, 0),
            ins(Op::LoadK, 1, 4, 0, 0),
            ins(Op::Return0, 0, 0, 0, 0),
        ],
        lines: vec![1, 2, 2, 3],
        ..Proto::default()
    };

    compact(&mut p);

    assert_eq!(p.code.len(), 3);
    assert_eq!(target(0, p.code[0]), 2);
    assert_eq!(Op::from_u8(p.code[1].code()), Some(Op::MoveK));
    assert_eq!(p.lines, vec![1, 2, 3]);
}

#[test]
fn backward_jump_relocates_across_fused_pair() {
    let mut p = Proto {
        code: vec![
            ins(Op::Return0, 0, 0, 0, 0),
            ins(Op::Move, 0, 3, 0, 0),
            ins(Op::LoadK, 1, 4, 0, 0),
            ins(Op::Jmp, 0, 0, 0, -4),
        ],
        lines: vec![1, 2, 2, 3],
        ..Proto::default()
    };

    compact(&mut p);

    assert_eq!(p.code.len(), 3);
    assert_eq!(Op::from_u8(p.code[1].code()), Some(Op::MoveK));
    assert_eq!(target(2, p.code[2]), 0);
    assert_eq!(p.code[2].sd(), -3);
}

#[test]
fn fused_pair_keeps_line_and_relocates_notes() {
    let mut p = Proto {
        code: vec![
            ins(Op::Move, 0, 3, 0, 0),
            ins(Op::LoadK, 1, 4, 0, 0),
            ins(Op::Return0, 0, 0, 0, 0),
        ],
        lines: vec![8, 8, 9],
        notes: vec![
            VarNote {
                pc: 1,
                slot: 0,
                kind: VarKind::Local,
                name: (0, 1),
            },
            VarNote {
                pc: 2,
                slot: 1,
                kind: VarKind::Global,
                name: (1, 2),
            },
        ],
        names: "xy".to_owned(),
        ..Proto::default()
    };

    compact(&mut p);

    assert_eq!(Op::from_u8(p.code[0].code()), Some(Op::MoveK));
    assert_eq!(p.lines, vec![8, 9]);
    assert_eq!(p.notes[0].pc, 0);
    assert_eq!(p.notes[1].pc, 1);
}

#[test]
fn different_source_lines_block_pairing() {
    let mut p = Proto {
        code: vec![ins(Op::Move, 0, 3, 0, 0), ins(Op::LoadK, 1, 4, 0, 0)],
        lines: vec![8, 9],
        ..Proto::default()
    };

    compact(&mut p);

    assert_eq!(p.code.len(), 2);
    assert_eq!(p.lines, vec![8, 9]);
}

#[test]
fn return_literal_fusions_execute_with_signed_immediates_and_constants() {
    use crate::value::Value;
    use crate::vm::Vm;

    let mut imm = Proto {
        code: vec![ins(Op::LoadI, 0, (-317i16) as u16, 0, 0), ins(Op::Return1, 0, 0, 0, 0)],
        lines: vec![1, 1],
        regs: 1,
        ..Proto::default()
    };
    compact(&mut imm);
    assert_eq!(Op::from_u8(imm.code[0].code()), Some(Op::ReturnI));
    let mut vm = Vm::new();
    let f = vm.load(Box::new(imm));
    assert_eq!(vm.call(f, &[]).unwrap(), [Value::int(-317)]);

    let mut konst = Proto {
        code: vec![ins(Op::LoadK, 0, 0, 0, 0), ins(Op::Return1, 0, 0, 0, 0)],
        consts: vec![Value::int(991)],
        lines: vec![1, 1],
        regs: 1,
        ..Proto::default()
    };
    compact(&mut konst);
    assert_eq!(Op::from_u8(konst.code[0].code()), Some(Op::ReturnK));
    let f = vm.load(Box::new(konst));
    assert_eq!(vm.call(f, &[]).unwrap(), [Value::int(991)]);
}

#[test]
fn move2_preserves_sequential_overlap_semantics() {
    use crate::value::Value;
    use crate::vm::Vm;

    let mut p = Proto {
        code: vec![ins(Op::Move, 1, 0, 0, 0), ins(Op::Move, 2, 1, 0, 0), ins(Op::Return, 1, 3, 0, 0)],
        lines: vec![1, 1, 2],
        params: 1,
        regs: 3,
        ..Proto::default()
    };
    compact(&mut p);
    assert_eq!(Op::from_u8(p.code[0].code()), Some(Op::Move2));
    let mut vm = Vm::new();
    let f = vm.load(Box::new(p));
    assert_eq!(vm.call(f, &[Value::int(73)]).unwrap(), [Value::int(73), Value::int(73)]);
}
