use super::*;

#[test]
fn packed_word_preserves_tagged_fields() {
    let values = [
        0,
        Instr::FIELD_PAYLOAD_MASK,
        SET_THIS_REGISTER,
        RETURN_REGISTER,
        Instr::FIELD_PAYLOAD_MASK | SET_THIS_REGISTER | RETURN_REGISTER,
    ];
    for value in values {
        let instruction = Instr::new(
            Op::Binary,
            value,
            value,
            value,
            Instr::NARROW_IMMEDIATE_MASK,
        );
        assert_eq!(
            (instruction.a(), instruction.b(), instruction.c()),
            (value, value, value)
        );
        assert_eq!(instruction.imm(), Instr::NARROW_IMMEDIATE_MASK);
    }
    assert_eq!(std::mem::size_of::<Instr>(), 8);
}

#[test]
fn packed_word_preserves_declared_special_domains() {
    for base in [Instr::FIELD_SENTINEL_START, u16::MAX] {
        assert_eq!(Instr::new(Op::GetField, 0, base, 0, 0).b(), base);
    }
    let compound = (PACKED_PAIR_HIGH_MASK << PACKED_PAIR_SOURCE_SHIFT) | PACKED_PAIR_LOW_MASK;
    assert_eq!(Instr::new(Op::Call, 0, 0, 0, compound).imm(), compound);
}

#[test]
fn packed_word_rejects_every_overflow_axis() {
    assert!(Instr::try_new(Op::Binary, Instr::FIELD_PAYLOAD_MASK + 1, 0, 0, 0).is_none());
    assert!(Instr::try_new(Op::Binary, 0, Instr::FIELD_RESERVED_TAG_MASK, 0, 0).is_none());
    assert!(Instr::try_new(Op::Binary, 0, 0, Instr::FIELD_RESERVED_TAG_MASK, 0).is_none());
    assert!(Instr::try_new(Op::Binary, 0, 0, 0, Instr::NARROW_IMMEDIATE_MASK + 1).is_none());
    assert!(
        Instr::try_new(
            Op::Call,
            0,
            0,
            0,
            (PACKED_PAIR_HIGH_MASK + 1) << PACKED_PAIR_SOURCE_SHIFT
        )
        .is_none()
    );
    assert!(Instr::try_new(Op::Call, 0, 0, 0, PACKED_PAIR_LOW_MASK + 1).is_none());
}

#[test]
fn wide_marker_round_trips_the_full_side_table_index() {
    let index = (1_usize << (u64::BITS - Instr::OP_BITS - 1))
        | (0x1234 << (Instr::FIELD_BITS * 2))
        | (0x2345 << Instr::FIELD_BITS)
        | 0x3456;
    let instruction = Instr::wide(index).unwrap();
    assert!(instruction.is_wide());
    assert_eq!(instruction.wide_index(), index);
    assert_eq!(
        (instruction.a(), instruction.b(), instruction.c()),
        (0x3456, 0x2345, 0x1234)
    );
}

#[test]
fn writes_preserve_field_pair_and_window_order() {
    let pair =
        ImmediateLayout::register_pair_immediate(Register::from_raw(8), Register::from_raw(3));
    let store = crate::bytecode::NUMERIC_LOCAL_INC_STORE;
    let cases: &[(WideInstruction, &[u16])] = &[
        (
            WideInstruction::new(Op::YieldStar, 3, 0, 5, pair),
            &[3, 5, 8, 3],
        ),
        (WideInstruction::new(Op::LoadNameCall, 5, 5, 0, 0), &[5, 5]),
        (WideInstruction::new(Op::LoadLocal, 6, 2, store, 0), &[6, 2]),
        (WideInstruction::new(Op::WasmFillRegisters, 0, 4, 0, 0), &[]),
        (
            WideInstruction::new(Op::WasmFillRegisters, 0, 4, 3, 0),
            &[4, 5, 6],
        ),
        (
            WideInstruction::new(Op::WasmFillRegisters, 0, u16::MAX - 1, 3, 0),
            &[u16::MAX - 1],
        ),
    ];
    for &(row, expected) in cases {
        assert!(
            row.written_registers()
                .map(Register::raw)
                .eq(expected.iter().copied())
        );
        if let Some(packed) = Instr::try_new(row.op(), row.a(), row.b(), row.c(), row.imm()) {
            assert!(packed.written_registers().eq(row.written_registers()));
        }
    }
}

#[test]
fn loop_windows_follow_the_explicit_output() {
    let base = 3;
    let window = base..base + crate::bytecode::LOOP_WINDOW_LEN;
    let prep = WideInstruction::new(Op::CountedLoopPrep, base, 0, 0, 0);
    assert!(
        prep.written_registers()
            .map(Register::raw)
            .eq(window.clone())
    );
    let step = WideInstruction::new(Op::CountedLoopStep, 1, base, 0, 0);
    assert!(
        step.written_registers()
            .map(Register::raw)
            .eq([1].into_iter().chain(window))
    );
}

/// Independent catalog walk, including duplicate destinations and dynamic flags.
fn expected_writes(row: WideInstruction) -> Vec<Register> {
    let op = row.op();
    let mut writes = Vec::new();
    for &field in InstructionField::ALL {
        let output = match op.field_layout(field) {
            FieldLayout::ResultRegister => row.defined_register(),
            FieldLayout::OptionalRegister => row.optional_register_b(),
            FieldLayout::NumericLocalTarget => row.numeric_local_store_target().map(|t| t.register),
            layout if layout.writes_register() => Some(Register::from_raw(row.field_value(field))),
            _ => None,
        };
        writes.extend(output);
    }
    if op.traits().has(Traits::DEFINES_REGISTER_PAIR) {
        let (first, second) = row.register_pair();
        writes.extend([first, second]);
    }
    let fill = if op.traits().has(Traits::REGISTER_FILL) {
        let window = row.register_window();
        register_run(window.base.raw(), window.count)
    } else if let Some(&base) = InstructionField::ALL
        .iter()
        .find(|&&field| op.field_layout(field) == FieldLayout::LoopWindowBase)
    {
        register_run(row.field_value(base), crate::bytecode::LOOP_WINDOW_LEN)
    } else {
        0..0
    };
    writes.extend(fill.map(Register::from_raw));
    writes
}

#[test]
fn projected_writes_match_layout_order() {
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        for flags in [0, RETURN_REGISTER, SET_THIS_REGISTER, !REGISTER_MASK] {
            for (b, c) in [
                (0, 0),
                (4, 3),
                (6, crate::bytecode::NUMERIC_LOCAL_INC_STORE),
            ] {
                let row = WideInstruction::new(op, flags | 2, b, c, 9);
                assert!(row.written_registers().eq(expected_writes(row)), "{row:?}");
                if let Some(packed) = Instr::try_new(op, row.a(), b, c, 9) {
                    assert!(
                        packed.written_registers().eq(expected_writes(row)),
                        "{row:?}"
                    );
                }
            }
        }
    }
}
