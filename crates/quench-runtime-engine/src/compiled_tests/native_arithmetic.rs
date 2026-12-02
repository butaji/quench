//! Compiled-tier regressions: native arithmetic.

use super::*;

#[cfg(all(target_arch = "x86_64", unix))]
#[derive(Clone, Copy, Debug)]
enum Shape {
    Rotate,
    DistinctInputs,
    SignedRight,
    NonComplementaryShift,
}



/// The left-shift amount of a rotation by `rotate`; the non-complementary shape shifts one bit less.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_left_amount(rotate: u32, shape: Shape) -> u32 {
    u64::BITS - rotate - u32::from(matches!(shape, Shape::NonComplementaryShift))
}

/// The second input of a rotation kernel: a separate load for distinct inputs, else the first input.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_second_input(
    builder: &mut FunctionBuilder<'_>,
    shape: Shape,
    memory: MemFlagsData,
    cast: MemFlagsData,
    address: ir::Value,
    first: ir::Value,
) -> ir::Value {
    if matches!(shape, Shape::DistinctInputs) {
        let value = builder.ins().load(types::I8X16, memory, address, 0);
        builder.ins().bitcast(types::I64X2, cast, value)
    } else {
        first
    }
}

/// The left and right shifted halves of a rotation kernel: the first input shifted left by its
/// complement amount, and the second shifted right, arithmetically for the signed shape.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_shifts(
    builder: &mut FunctionBuilder<'_>,
    shape: Shape,
    rotate: u32,
    first: ir::Value,
    second: ir::Value,
) -> (ir::Value, ir::Value) {
    let left_amount = rotation_left_amount(rotate, shape);
    let left_count = builder.ins().iconst(types::I32, i64::from(left_amount));
    let right_count = builder.ins().iconst(types::I32, i64::from(rotate));
    let left = builder.ins().ishl(first, left_count);
    let right = if matches!(shape, Shape::SignedRight) {
        builder.ins().sshr(second, right_count)
    } else {
        builder.ins().ushr(second, right_count)
    };
    (left, right)
}


/// Writes the two inputs' 64-bit lanes into their byte buffers at `offset`.
#[cfg(all(target_arch = "x86_64", unix))]
fn fill_rotation_lanes(
    first: &mut [u8; 32],
    second: &mut [u8; 32],
    offset: usize,
    left: [u64; 2],
    right: [u64; 2],
) {
    for lane in 0..2 {
        let start = offset + lane * std::mem::size_of::<u64>();
        first[start..start + 8].copy_from_slice(&left[lane].to_le_bytes());
        second[start..start + 8].copy_from_slice(&right[lane].to_le_bytes());
    }
}

/// Checks that each output lane at `offset` holds the scalar rotation of its inputs.
#[cfg(all(target_arch = "x86_64", unix))]
fn assert_rotated_lanes(
    output: &[u8; 32],
    offset: usize,
    left: [u64; 2],
    right: [u64; 2],
    shape: Shape,
    rotate: u32,
    reversed: bool,
    left_amount: u32,
) {
    for lane in 0..2 {
        let right = if matches!(shape, Shape::SignedRight) {
            (right[lane] as i64).wrapping_shr(rotate) as u64
        } else {
            right[lane].wrapping_shr(rotate)
        };
        let expected = left[lane].wrapping_shl(left_amount) | right;
        let start = offset + lane * std::mem::size_of::<u64>();
        assert_eq!(
            &output[start..start + 8],
            &expected.to_le_bytes(),
            "{shape:?}, rotate={rotate}, reversed={reversed}, offset={offset}"
        );
    }
    assert!(
        output[..offset]
            .iter()
            .chain(output[offset + 16..].iter())
            .all(|byte| *byte == 0xa5)
    );
}

/// Checks one rotation kernel at every input case, offset and lane against the scalar rotation.
#[cfg(all(target_arch = "x86_64", unix))]
fn assert_rotation_matches(
    run: unsafe extern "C" fn(*const u8, *const u8, *mut u8),
    cases: [u64; 10],
    shape: Shape,
    rotate: u32,
    reversed: bool,
    left_amount: u32,
) {
    for offset in [0, 1, 7] {
        for index in 0..cases.len() {
            let (left, right) = rotation_input_pair(shape, &cases, index);
            let mut first = [0u8; 32];
            let mut second = [0u8; 32];
            let mut output = [0xa5u8; 32];
            fill_rotation_lanes(&mut first, &mut second, offset, left, right);
            unsafe {
                run(
                    first.as_ptr().add(offset),
                    second.as_ptr().add(offset),
                    output.as_mut_ptr().add(offset),
                )
            };
            assert_rotated_lanes(
                &output,
                offset,
                left,
                right,
                shape,
                rotate,
                reversed,
                left_amount,
            );
        }
    }
}

/// The two operand lanes for the case at `index`: the left is the case and another case, and the
/// right is the left's complement under the distinct-inputs shape, else the left again.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_input_pair(shape: Shape, cases: &[u64; 10], index: usize) -> ([u64; 2], [u64; 2]) {
    let left = [cases[index], cases[(index + 3) % cases.len()]];
    let right = if matches!(shape, Shape::DistinctInputs) {
        [!left[1], !left[0]]
    } else {
        left
    };
    (left, right)
}





/// Shuffles the loaded vector with a poisoned vector by the selector, taking each lane from the right
/// operand when `rhs` is set.
fn shuffle_with_poison(
    builder: &mut FunctionBuilder<'_>,
    value: ir::Value,
    selector: u8,
    rhs: bool,
) -> ir::Value {
    let lanes: Vec<u8> = (0..16)
        .map(|byte| ((selector >> ((byte / 4) * 2)) & 3) * 4 + byte % 4 + if rhs { 16 } else { 0 })
        .collect();
    let mask = builder
        .func
        .dfg
        .immediates
        .push(ir::ConstantData::from(lanes));
    let poison = builder
        .func
        .dfg
        .constants
        .insert(ir::ConstantData::from(vec![0x5a; 16]));
    let poison = builder.ins().vconst(types::I8X16, poison);
    let (left, right) = if rhs {
        (poison, value)
    } else {
        (value, poison)
    };
    builder.ins().shuffle(left, right, mask)
}

/// Loads one u32x4 input, shuffled from it and a poisoned vector by the selector when there is one.
fn shuffled_lane_input(
    builder: &mut FunctionBuilder<'_>,
    shuffle: Option<(u8, bool)>,
    address: ir::Value,
) -> ir::Value {
    let value = builder
        .ins()
        .load(types::I8X16, MemFlagsData::trusted(), address, 0);
    let value = if let Some((selector, rhs)) = shuffle {
        shuffle_with_poison(builder, value, selector, rhs)
    } else {
        value
    };
    builder.ins().bitcast(
        types::I32X4,
        MemFlagsData::new().with_endianness(ir::Endianness::Little),
        value,
    )
}

