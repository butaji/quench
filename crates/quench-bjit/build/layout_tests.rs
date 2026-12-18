use super::*;

fn reorder(code: &[u8], relocs: &[Reloc]) -> Option<TableRow> {
    Decoded::read(&mut Scratch::default(), code).reorder(relocs)
}

const EXIT0: u8 = 2;
const TAKEN: u8 = 1;
const JE_REL8: u8 = 0x74;
const JE: [u8; 2] = [JCC_ESCAPE, 0x84];
const JNE: [u8; 2] = [JCC_ESCAPE, 0x85];
const NOP: u8 = 0x90;
const INC_EAX: [u8; 2] = [0xff, 0xc0];
const HOLE_JMP: [u8; JMP_LEN] = [JMP_REL32, 0, 0, 0, 0];
const NO_FIELD: [u8; REL32_BYTES] = [0; REL32_BYTES];

fn successor(offset: u16, hole: u8) -> Reloc {
    (offset, SUCCESSOR, hole, REL32_ADDEND)
}

#[test]
fn ordered_fields_borrow_row_offsets_until_relocation() {
    // nop; mov dword ptr [rip + disp32], imm32; jmp NEXT
    let code = [
        NOP, 0xc7, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, JMP_REL32, 0, 0, 0, 0,
    ];
    let field = |offset| (offset, crate::class::ABS32, 0, 0);
    let fields = [field(3), field(7), successor(12, 0)];
    let mut ops = Vec::new();
    let mut projection = Projection {
        fields: std::borrow::Cow::Borrowed(&fields),
        ops: &mut ops,
    };
    let mut buffer = Scratch::default();
    let decoded = Decoded::read(&mut buffer, &code);
    operations(decoded.code, &mut decoded.scratch.instructions, &mut projection).unwrap();
    assert!(projection.relocs(&projection.ops[0]).is_empty());
    assert!(std::ptr::eq(projection.relocs(&projection.ops[1]), &fields[..2]));
    assert!(std::ptr::eq(projection.relocs(&projection.ops[2]), &fields[2..]));
    let mut layout = TableRow { code: Vec::new(), hot_len: 0, relocs: Vec::new() };
    layout.relocate(&projection, &[0, 4, 14], 1, 14).unwrap();
    assert_eq!(layout.relocs, [field(6), field(10)]);
}

#[test]
fn each_short_condition_folds_with_unsorted_relocations() {
    for condition in 0..=CONDITION_MASK {
        let code = [&[0x70 | condition, 5][..], &HOLE_JMP, &HOLE_JMP].concat();
        let layout = reorder(&code, &[successor(8, EXIT0), successor(3, 0)]).unwrap();
        assert_eq!(&layout.code[..2], &[JCC_ESCAPE, JCC_NEAR_BASE | condition]);
        assert_eq!(layout.relocs, [successor(2, EXIT0), successor(7, 0)]);
    }
}

#[test]
fn guard_miss_to_next_preserves_the_taken_tail() {
    // jne L; nop; jmp TAKEN; L: jmp NEXT
    let code = [&[0x75, 6, NOP][..], &HOLE_JMP, &HOLE_JMP].concat();
    let layout = reorder(&code, &[successor(4, TAKEN), successor(9, 0)]).unwrap();
    assert_eq!(
        layout.code,
        [&JNE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat()
    );
    assert_eq!(layout.relocs, [successor(2, 0), successor(8, TAKEN)]);
    assert_eq!(layout.hot_len, layout.code.len());
}

#[test]
fn alternate_runs_keep_their_own_jump_to_the_same_successor() {
    // je NEXT; jne L; nop; jmp TAKEN; L: inc eax; jmp TAKEN
    let code = [
        &JE[..],
        &NO_FIELD,
        &JNE,
        &6i32.to_le_bytes(),
        &[NOP],
        &HOLE_JMP,
        &INC_EAX,
        &HOLE_JMP,
    ]
    .concat();
    let fields = [successor(2, 0), successor(14, TAKEN), successor(21, TAKEN)];
    let layout = reorder(&code, &fields).unwrap();
    assert_eq!(layout.hot_len, 18);
    assert_eq!(
        layout.relocs,
        [fields[0], (8, SUCCESSOR, LOCAL, 18), fields[1], fields[2]]
    );
}

/// `jne L; nop; jmp NEXT; L: jmp EXIT` becomes `jne EXIT; nop; jmp NEXT`: no cold part.
#[test]
fn a_cold_trampoline_folds_into_its_branch() {
    let code = [&JNE[..], &6i32.to_le_bytes(), &[NOP], &HOLE_JMP, &HOLE_JMP].concat();
    let layout = reorder(&code, &[successor(8, 0), successor(13, EXIT0)]).expect("the pattern");
    assert_eq!(
        layout.code,
        [&JNE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat()
    );
    assert_eq!(layout.relocs, [successor(2, EXIT0), successor(8, 0)]);
    assert_eq!(layout.hot_len, layout.code.len());
}

/// A short branch to code behind `jmp NEXT`: the cold code moves to the cold part and the
/// branch widens to rel32 with a `LOCAL` relocation to it.
#[test]
fn a_short_branch_widens_and_the_cold_block_moves() {
    let code = [&[JE_REL8, 6, NOP][..], &HOLE_JMP, &INC_EAX, &HOLE_JMP].concat();
    let layout = reorder(&code, &[successor(4, 0), successor(11, EXIT0)]).expect("the pattern");
    let hot = [&JE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat();
    assert_eq!(layout.code, [&hot[..], &INC_EAX, &HOLE_JMP].concat());
    assert_eq!(layout.hot_len, hot.len());
    assert_eq!(
        layout.relocs,
        [
            (2, SUCCESSOR, LOCAL, hot.len() as i32),
            successor(8, 0),
            successor(15, EXIT0)
        ]
    );
}

/// A cold block between `jmp NEXT` and the trampoline: the trampoline folds away and the
/// block moves behind the hot part.
#[test]
fn a_cold_block_between_the_continuation_and_the_trampoline_moves() {
    let code = [
        &JE[..],
        &19i32.to_le_bytes(),
        &JNE,
        &6i32.to_le_bytes(),
        &[NOP],
        &HOLE_JMP,
        &INC_EAX,
        &HOLE_JMP,
        &HOLE_JMP,
    ]
    .concat();
    let relocs = [successor(14, 0), successor(21, TAKEN), successor(26, EXIT0)];
    let layout = reorder(&code, &relocs).expect("the pattern");
    let hot = [&JE[..], &NO_FIELD, &JNE, &NO_FIELD, &[NOP], &HOLE_JMP].concat();
    assert_eq!(layout.code, [&hot[..], &INC_EAX, &HOLE_JMP].concat());
    let cold_start = hot.len() as i32;
    assert_eq!(
        layout.relocs,
        [
            successor(2, EXIT0),
            (8, SUCCESSOR, LOCAL, cold_start),
            successor(14, 0),
            successor(21, TAKEN)
        ]
    );
}

#[test]
fn a_shard_reuses_storage_across_rejected_and_encoded_rows() {
    let mut buffer = Scratch {
        address: vec![usize::MAX; 4],
        holes: vec![(0, (0, 0))],
        ..Scratch::default()
    };
    let storage = buffer.address.as_ptr();
    let holes = buffer.holes.as_ptr();
    let mut ops = None;
    let next = [successor(1, 0)];
    for _ in 0..2 {
        let rejected = Decoded::read(&mut buffer, &[NOP, NOP, 0xc3]);
        assert!(rejected.reorder(&[]).is_none());
        let code = [&[NOP, 0xc3][..], &HOLE_JMP].concat();
        let rejected = Decoded::read(&mut buffer, &code);
        assert!(rejected.reorder(&[successor(3, 0)]).is_none());
        assert_eq!(buffer.ops.len(), 1);
        let rejected_ops = buffer.ops.as_ptr();
        let row = Decoded::read(&mut buffer, &HOLE_JMP);
        assert_eq!(row.instructions().len(), 1);
        assert!(row.reorder(&next).is_none());
        let code = [&[JE_REL8, 5][..], &HOLE_JMP, &HOLE_JMP].concat();
        let layout = Decoded::read(&mut buffer, &code)
            .reorder(&[successor(3, 0), successor(8, EXIT0)])
            .unwrap();
        assert_eq!(buffer.ops.as_ptr(), rejected_ops);
        assert_eq!(layout.hot_len, layout.code.len());
        assert_eq!(buffer.address.as_ptr(), storage);
        assert_eq!(buffer.holes.as_ptr(), holes);
        assert_eq!(buffer.holes.len(), 1);
        assert_eq!(buffer.address, [0, JCC_LEN]);
        if let Some(pointer) = ops {
            assert_eq!(buffer.ops.as_ptr(), pointer);
        } else {
            ops = Some(buffer.ops.as_ptr());
        }
        assert!(!buffer.ops.is_empty());
    }
}

/// A row that returns, or has no continuation jump, keeps its built bytes.
#[test]
fn other_rows_are_left_alone() {
    assert!(reorder(&[0xc3], &[]).is_none());
    assert!(reorder(&[&[NOP][..], &HOLE_JMP].concat(), &[successor(2, EXIT0)]).is_none());
}

#[test]
fn near_guards_need_sorted_external_fields_to_stay_in_place() {
    let code = [&JE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat();
    let fields = [successor(2, EXIT0), successor(8, 0)];
    let mut buffer = Default::default();
    let row = Decoded::read(&mut buffer, &code);
    assert!(row.already_placed(&fields));
    assert!(!row.already_placed(&fields[1..]));
    assert!(!row.already_placed(&[fields[1], fields[0]]));
    assert!(!row.already_placed(&[fields[0], fields[0], fields[1]]));
    assert!(row.reorder(&fields).is_none());
    assert!(reorder(&code, &fields[1..]).is_some());
}

#[test]
fn short_guards_must_land_on_a_local_instruction_without_patching() {
    let mut buffer = Default::default();
    let fields = [successor(5, 0)];
    let code = [&[JE_REL8, 2][..], &INC_EAX, &HOLE_JMP].concat();
    let row = Decoded::read(&mut buffer, &code);
    assert!(row.already_placed(&fields));
    assert!(!row.already_placed(&[successor(1, EXIT0), fields[0]]));
    for displacement in [1, 7] {
        let code = [&[JE_REL8, displacement][..], &INC_EAX, &HOLE_JMP].concat();
        assert!(!Decoded::read(&mut buffer, &code).already_placed(&fields));
    }
}

#[test]
fn alignment_padding_needs_encoder_normalization() {
    let code = [&[JE_REL8, 3, 0x66, 0x66, NOP][..], &HOLE_JMP].concat();
    let layout = reorder(&code, &[successor(6, 0)]).unwrap();
    assert!(layout.code.len() < code.len());
}

#[test]
fn short_branch_reach_accounts_for_all_widened_guards() {
    let mut code = vec![JE_REL8, 0, JE_REL8, 0];
    code.resize(i8::MAX as usize - 2 * REL32_BYTES - JMP_LEN, NOP);
    code.extend(HOLE_JMP);
    for expected in [true, false] {
        let field = successor((code.len() - REL32_BYTES) as u16, 0);
        assert_eq!(Decoded::read(&mut Scratch::default(), &code).already_placed(&[field]), expected);
        code.insert(0, NOP);
    }
}
