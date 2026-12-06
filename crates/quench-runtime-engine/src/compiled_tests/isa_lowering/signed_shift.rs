


/// The result of a shift pair: the right shift, optionally xored with the left shift and masked by
/// the filter, at the width `ty` and widened to 64 bits.
// HAND-WRITTEN [emits machine code by hand]
// Why: emits the xor, mask and widen instructions for the pair's result by hand at the chosen width
// Delete by: the mask and widen steps should come from the row's Emit projection through the emit driver, not hand built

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
