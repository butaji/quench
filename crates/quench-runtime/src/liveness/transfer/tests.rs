use super::*;
use crate::liveness::tests::NO_METHODS;

/// Window 0 and windows past it, over which a wide body's liveness is solved.
fn windows() -> [Window; 3] {
    [Window::FIRST, Window::of(1), Window::of(2)]
}

#[test]
fn fixed_transfers_match_the_general_derivation() {
    // Every op with a fixed transfer, over field values in and past the set's width and
    // every result flag combination the A field can carry, in each window.
    let values: [u16; 7] = [0, 1, 63, 128, 511, 513, u16::MAX >> 4];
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
            for (&b, &c) in values
                .iter()
                .flat_map(|b| values.iter().map(move |c| (b, c)))
            {
                let instruction = WideInstruction::new(op, a, b, c, 0);
                for window in windows() {
                    assert_eq!(
                        uses_in(instruction, window, NO_METHODS, &[], &[]),
                        general_uses(instruction, window, NO_METHODS, &[], &[]),
                        "{op:?} {a} {b} {c} {window:?}"
                    );
                    assert_eq!(
                        definitions_in(instruction, window, &[]),
                        general_definitions(instruction, window, &[]),
                        "{op:?} {a} {b} {c} {window:?}"
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}

#[test]
fn every_register_lies_in_exactly_one_window_at_its_offset() {
    let width = RegisterSet::BITS as usize;
    for register in [0, 1, 511, 512, 513, 1023, 1024, 1100, u16::MAX] {
        let owner = Window::of(usize::from(register) / width);
        let held: Vec<_> = (0..=usize::from(u16::MAX) / width)
            .map(Window::of)
            .filter(|window| !window.bit(register).is_empty())
            .collect();
        assert_eq!(held, [owner], "register {register}");
        assert!(owner.bit(register).contains(usize::from(register) % width));
    }
}

#[test]
fn register_ranges_are_their_registers_bits() {
    let width = RegisterSet::BITS as u16;
    let bases = (0..2 * width + 4)
        .step_by(7)
        .chain([width - 1, width, u16::MAX - 2, u16::MAX]);
    for base in bases {
        for count in (0..2 * width + 4).step_by(5).chain([1, u16::MAX - base]) {
            for window in windows() {
                let expected = (0..count)
                    .filter_map(|offset| base.checked_add(offset))
                    .fold(RegisterSet::default(), |mask, register| {
                        mask | window.bit(register)
                    });
                assert_eq!(
                    window.range(base, count),
                    expected,
                    "base {base} count {count} {window:?}"
                );
            }
        }
    }
}
