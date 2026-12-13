//! Live-linker part: see `live`.

use super::*;
use quench_runtime::vm::native_code::relocatable_code::RelocKind;

/// The bytes of one local veneer: `ldr x16, #8; br x16; .quad target`.
pub(super) const VENEER_BYTES: usize = 16;
/// `ldr x16, #8`: the literal eight bytes on, the target.
pub(super) const VENEER_LDR_X16: u32 = 0x5800_0050;
/// `br x16`.
pub(super) const VENEER_BR_X16: u32 = 0xD61F_0200;
pub(super) const VENEER_WORD_BYTES: usize = 4;
/// The high half of a 64-bit target address, which a veneer stores in its own word.
pub(super) const HALF_ADDRESS_BITS: u32 = 32;

/// The stubs an `Arm64Call` the branch cannot reach takes: `ldr x16, #8; br x16; .quad target`,
/// written beside the code in the same block, which the branch reaches however far the block is
/// from the target (a code heap mmap'd ~885 MB from the executable's helpers on macOS arm64).
pub(super) struct Veneers<'a> {
    base: u64,
    next: usize,
    out: &'a mut [u8],
}

impl Veneers<'_> {
    /// The address of a stub branching to `target`, written on first use.
    pub(super) fn emit(&mut self, target: u64) -> u64 {
        let at = self.next * VENEER_BYTES;
        self.next += 1;
        let words = [
            VENEER_LDR_X16,
            VENEER_BR_X16,
            target as u32,
            (target >> HALF_ADDRESS_BITS) as u32,
        ];
        for (index, word) in words.iter().enumerate() {
            let word = word.to_le_bytes();
            self.out[at + index * VENEER_WORD_BYTES
                ..at + index * VENEER_WORD_BYTES + VENEER_WORD_BYTES]
                .copy_from_slice(&word);
        }
        self.base + at as u64
    }
}

/// The veneers of a block whose stubs start at `base`, written to `out`.
pub(super) fn veneers_at(base: u64, out: &mut [u8]) -> Veneers<'_> {
    Veneers { base, next: 0, out }
}

/// The stub space one lane body's placement may need (`link_lane_at`).
pub fn stub_bytes_in_lane(code: &RelocatableCode) -> usize {
    code.relocations
        .iter()
        .filter(|relocation| relocation.kind == RelocKind::Arm64Call)
        .count()
        * VENEER_BYTES
}

/// The stub space a block of `image` may need: one per `Arm64Call`, the costliest case.
pub(super) fn veneer_bytes(image: &AotImage) -> usize {
    image
        .functions
        .iter()
        .map(|function| {
            std::iter::once(&function.base.code)
                .chain(function.lane.as_ref().map(|lane| &lane.code))
                .map(|code| {
                    code.relocations
                        .iter()
                        .filter(|relocation| {
                            relocation.kind == RelocKind::Arm64Call
                        })
                        .count()
                })
                .sum::<usize>()
        })
        .sum::<usize>()
        * VENEER_BYTES
}
