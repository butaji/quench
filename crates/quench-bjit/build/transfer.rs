//! What a row's machine code may do around its holes, per architecture: transfer control only
//! through a successor relocation, return only from the routines that return, and fill a value
//! hole only through the instruction the patcher rewrites.

use crate::checks::{CALL_ROW_PREFIX, ENTRY_PREFIX, LEAVE_PREFIX};
use crate::class::{ABS64, BRANCH14, BRANCH19, BRANCH26, MOVW, REL32_BYTES};
use iced_x86::{Code, Instruction};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

/// Rows named so may `call` (the entry thunk) or return (the leave routines).
pub fn may_call(row: &str) -> bool {
    row.starts_with(ENTRY_PREFIX)
}
pub fn may_return(row: &str) -> bool {
    row.starts_with(LEAVE_PREFIX) || may_call(row)
}

/// Bytes of a `movabs` immediate, the field a 64-bit value hole sits on.
const IMM64_BYTES: usize = 8;

/// One decode per row for all transfer and value checks. Fixed-width AArch64
/// instructions can be addressed directly in the original byte slice.
pub(super) enum Instructions<'a> {
    X86(crate::layout::Decoded<'a>),
    Arm(&'a [u8]),
}

impl<'a> Instructions<'a> {
    pub(super) fn read(arch: Arch, code: &'a [u8], buffer: &'a mut Vec<Instruction>) -> Self {
        match arch {
            Arch::X86_64 => Self::X86(crate::layout::Decoded::read(buffer, code)),
            Arch::Aarch64 => Self::Arm(code),
        }
    }
}

/// Instructions are contiguous and ordered by their exclusive end address.
/// The field must fit within the instruction ending at `at + width`.
fn ends_at(instructions: &[Instruction], at: usize, width: usize) -> Option<&Instruction> {
    let field = instructions.first()?.ip().checked_add(at as u64)?;
    let end = field.checked_add(width as u64)?;
    let index = instructions
        .binary_search_by_key(&end, Instruction::next_ip)
        .ok()?;
    let instr = &instructions[index];
    (instr.ip() <= field).then_some(instr)
}

/// `blr xN`.
const A64_CALL_REG: (u32, u32) = (0xffff_fc1f, 0xd63f_0000);

const A64_RET: u32 = 0xd65f_03c0;
const A64_WORD: usize = 4;
/// (class, mask, pattern) of the instruction forms a successor relocation may sit on: `b`,
/// `b.cond`, `cbz`/`cbnz`, `tbz`/`tbnz`.
const A64_TRANSFERS: [(u8, u32, u32); 4] = [
    (BRANCH26, 0xfc00_0000, 0x1400_0000),
    (BRANCH19, 0xff00_0010, 0x5400_0000),
    (BRANCH19, 0x7e00_0000, 0x3400_0000),
    (BRANCH14, 0x7e00_0000, 0x3600_0000),
];
/// `bl`, which only the entry thunk may use.
const A64_CALL: (u8, u32, u32) = (BRANCH26, 0xfc00_0000, 0x9400_0000);
/// `movz`/`movk` (any width, any group): the move-wide class.
const A64_MOVE_WIDE: (u32, u32) = (0x1f80_0000, 0x1280_0000);

fn word_at(code: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(code[at..at + A64_WORD].try_into().unwrap())
}

/// A row transfers only through `jmp`/`jcc` (x86-64), `b`/`b.cond`/`cbz`/`tbz` (AArch64) holes.
pub(super) fn check_transfer(
    decoded: &Instructions,
    source: &crate::bytes::ObjectRow,
    at: usize,
    class: u8,
) -> Option<crate::layout::Flow> {
    let row = &source.name;
    let mut flow = None;
    let ok = match decoded {
        Instructions::X86(decoded) => {
            ends_at(decoded.instructions(), at, REL32_BYTES).is_some_and(|instr| {
                let end = at + REL32_BYTES;
                flow = Some(crate::layout::hole_flow(&source.code[end - instr.len()..end]));
                instr.is_jmp_short_or_near()
                    || instr.is_jcc_short_or_near()
                    || may_call(row) && instr.is_call_near()
            })
        }
        Instructions::Arm(code) => {
            let word = word_at(code, at);
            let matches_form =
                |(c, mask, pattern): (u8, u32, u32)| c == class && word & mask == pattern;
            // An entry routine calls the first row; a call row branches to its helper's hole on
            // Apple AArch64 (see `check_call`).
            A64_TRANSFERS.into_iter().any(matches_form)
                || (may_call(row) || row.starts_with(CALL_ROW_PREFIX)) && matches_form(A64_CALL)
        }
    };
    assert!(
        ok,
        "stencil {row}: relocation at {at} is not a jump or conditional branch (a call?): class {class} word {:08x} preceding bytes {:02x?}",
        word_at(source.code, at),
        &source.code[at.saturating_sub(3)..at]
    );
    flow
}

/// A `call_*` row calls: indirectly (`call r64`, `call [r64]`, `blr`) everywhere but Apple AArch64,
/// where Mach-O forbids an absolute word in text and the helper site is a direct branch to the
/// hole's symbol (`bl`); any other row has no call.
pub(super) fn check_call(decoded: &Instructions, row: &str) {
    if !row.starts_with(CALL_ROW_PREFIX) {
        return;
    }
    let calls = match decoded {
        Instructions::X86(decoded) => decoded
            .instructions()
            .iter()
            .any(|instr| instr.code() == Code::Call_rm64),
        Instructions::Arm(code) => code.as_chunks::<A64_WORD>().0.iter().any(|word| {
            let word = word_at(word, 0);
            word & A64_CALL_REG.0 == A64_CALL_REG.1 || word & A64_CALL.1 == A64_CALL.2
        }),
    };
    assert!(calls, "stencil {row}: a call row with no indirect call");
}

/// A row that is not a returning routine contains no return.
pub(super) fn check_no_return(decoded: &Instructions, row: &str) {
    let returns = match decoded {
        Instructions::X86(decoded) => decoded
            .instructions()
            .last()
            .is_some_and(|instr| instr.code() == Code::Retnq),
        Instructions::Arm(code) => code
            .as_chunks::<A64_WORD>()
            .0
            .iter()
            .any(|w| word_at(w, 0) == A64_RET),
    };
    assert!(
        may_return(row) || !returns,
        "stencil {row} contains a `ret`"
    );
}

/// A 64-bit value hole sits on the instruction the patcher rewrites: a `movabs` immediate
/// (x86-64) or a move-wide (`MOVW`, AArch64).
pub(super) fn check_value_field(decoded: &Instructions, row: &str, at: usize, class: u8) {
    match decoded {
        Instructions::X86(decoded) if class == ABS64 => {
            let movabs = ends_at(decoded.instructions(), at, IMM64_BYTES)
                .is_some_and(|instr| instr.code() == Code::Mov_r64_imm64);
            assert!(
                movabs,
                "stencil {row}: the 64-bit hole at {at} is not a movabs immediate"
            );
        }
        Instructions::Arm(code) if class >= MOVW => {
            let (mask, pattern) = A64_MOVE_WIDE;
            assert!(
                word_at(code, at) & mask == pattern,
                "stencil {row}: a MOVW relocation at {at} is not on movz/movk"
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_must_end_at_an_instruction_and_fit_inside_it() {
        let bytes = [0x90, 0xe9, 0, 0, 0, 0, 0x90];
        let mut buffer = Vec::new();
        let Instructions::X86(decoded) = Instructions::read(Arch::X86_64, &bytes, &mut buffer)
        else {
            unreachable!()
        };
        assert!(
            ends_at(decoded.instructions(), 2, REL32_BYTES)
                .unwrap()
                .is_jmp_short_or_near()
        );
        assert!(ends_at(decoded.instructions(), 1, REL32_BYTES).is_none());
        assert!(ends_at(decoded.instructions(), 3, REL32_BYTES).is_none());
        assert!(ends_at(decoded.instructions(), usize::MAX, REL32_BYTES).is_none());
    }

    #[test]
    #[should_panic(expected = "not a movabs")]
    fn reject_value_field_across_instructions() {
        let bytes = [0x90; IMM64_BYTES];
        let mut buffer = Vec::new();
        let decoded = Instructions::read(Arch::X86_64, &bytes, &mut buffer);
        check_value_field(&decoded, "invalid", 0, ABS64);
    }
}
