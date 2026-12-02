use super::*;



/// The result of a shift pair: the right shift, optionally xored with the left shift and masked by
/// the filter, at the width `ty` and widened to 64 bits.
// HAND-WRITTEN [emits machine code by hand]
// Why: emits the xor, mask and widen instructions for the pair's result by hand at the chosen width
// Delete by: the mask and widen steps should come from the row's Emit projection through the emit driver, not hand built
fn shift_pair_result(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    left: ir::Value,
    right: ir::Value,
    filter: ir::Value,
    shared: bool,
    masked: bool,
) -> ir::Value {
    let result = if shared {
        builder.ins().bxor(left, right)
    } else {
        right
    };
    let result = if masked {
        builder.ins().band(result, filter)
    } else {
        result
    };
    if ty == types::I64 {
        result
    } else {
        builder.ins().uextend(types::I64, result)
    }
}

/// The one signed bitfield extract a 64-bit shift pair selects for the logical consumers of `code`.
#[cfg(target_arch = "aarch64")]
fn assert_one_signed_extract(code: &[u8], amount: u32, masked: bool) {
    // A64 Bitfield class, ignoring sf/opc and operand fields.
    const BITFIELD_CLASS_MASK: u32 = 0x1f80_0000;
    const BITFIELD_CLASS: u32 = 0x1300_0000;
    const SIGNED_BITFIELD_MASK: u32 = 0x7f80_0000;
    let bitfields = code
        .chunks_exact(std::mem::size_of::<u32>())
        .filter(|word| {
            u32::from_le_bytes((*word).try_into().unwrap()) & BITFIELD_CLASS_MASK == BITFIELD_CLASS
        })
        .count();
    assert_eq!(
        bitfields, 1,
        "one signed extract replaces both shifts, amount={amount}"
    );
    assert!(
        code.chunks_exact(std::mem::size_of::<u32>())
            .any(
                |word| u32::from_le_bytes(word.try_into().unwrap()) & SIGNED_BITFIELD_MASK
                    == BITFIELD_CLASS
            ),
        "logical consumers must retain the signed extract, amount={amount} masked={masked}"
    );
}

/// Runs a shift pair on each input value and filter, and checks it against the reference shift.
fn assert_signed_shift_pair_results(
    run: unsafe extern "C" fn(u64, u64) -> u64,
    ty: ir::Type,
    amount: u32,
    delta: u32,
    shared: bool,
    masked: bool,
) {
    let width = ty.bits();
    let mask = u64::MAX >> (u64::BITS - width);
    let retained_sign = 1_u64 << (width - amount - 1);
    for value in (0_u64..=255).chain([
        retained_sign,
        retained_sign - 1,
        mask,
        mask >> 1,
        !mask,
        u64::MAX,
    ]) {
        for filter in [0, 1, mask, !mask] {
            let left = value.wrapping_shl(amount) & mask;
            let signed = (left << (u64::BITS - width)) as i64 >> (u64::BITS - width);
            let right = (signed >> ((amount + delta) & (width - 1))) as u64 & mask;
            let expected = if shared { left ^ right } else { right };
            let expected = if masked { expected & filter } else { expected };
            assert_eq!(
                unsafe { run(value, filter) },
                expected,
                "{ty} shift={amount} delta={delta} shared={shared} masked={masked} value={value}"
            );
        }
    }
}
