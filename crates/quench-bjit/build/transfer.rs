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
pub(super) enum Instructions<'a, X = crate::layout::Decoded<'a>> {
    X86(X),
    Arm(&'a [u8]),
}

impl<'a> Instructions<'a> {
    pub(super) fn read(arch: Arch, code: &'a [u8], buffer: &'a mut crate::layout::Scratch) -> Self {
        match arch {
            Arch::X86_64 => Self::X86(crate::layout::Decoded::read(buffer, code)),
            Arch::Aarch64 => Self::Arm(code),
        }
    }

    pub(super) fn fields(&self) -> Fields<'_> {
        match self {
            Self::X86(row) => Instructions::X86(Cursor { code: row.instructions(), next: 0 }),
            Self::Arm(code) => Instructions::Arm(code),
        }
    }
}

/// Relocations usually arrive in order. Keep the last candidate so equal
/// offsets still check their own widths. Search only the prefix for a rewind.
pub(super) struct Cursor<'a> {
    code: &'a [Instruction],
    next: usize,
}

type Fields<'a> = Instructions<'a, Cursor<'a>>;

impl<'a> Cursor<'a> {
    fn ends_at(&mut self, at: usize, width: usize) -> Option<&'a Instruction> {
        let field = self.code.first()?.ip().checked_add(at as u64)?;
        let end = field.checked_add(width as u64)?;
        while self.next < self.code.len() && self.code[self.next].next_ip() < end {
            self.next += 1;
        }
        let instr = match self.code.get(self.next) {
            Some(instr) if instr.next_ip() == end => instr,
            _ => {
                let index = self.code[..self.next]
                    .binary_search_by_key(&end, Instruction::next_ip)
                    .ok()?;
                &self.code[index]
            }
        };
        (instr.ip() <= field).then_some(instr)
    }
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
    decoded: &mut Fields<'_>,
    source: &crate::bytes::ObjectRow<'_, '_>,
    at: usize,
    class: u8,
) -> Option<crate::layout::Flow> {
    let row = &source.name;
    let mut flow = None;
    let ok = match decoded {
        Instructions::X86(decoded) => {
            decoded.ends_at(at, REL32_BYTES).is_some_and(|instr| {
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
pub(super) fn check_value_field(decoded: &mut Fields<'_>, row: &str, at: usize, class: u8) {
    match decoded {
        Instructions::X86(decoded) if class == ABS64 => {
            let movabs = decoded.ends_at(at, IMM64_BYTES)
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
        let mut buffer = Default::default();
        let row = Instructions::read(Arch::X86_64, &bytes, &mut buffer);
        let Instructions::X86(mut decoded) = row.fields() else {
            unreachable!()
        };
        assert!(
            decoded.ends_at(2, REL32_BYTES)
                .unwrap()
                .is_jmp_short_or_near()
        );
        assert!(decoded.ends_at(1, REL32_BYTES).is_none());
        assert!(decoded.ends_at(3, REL32_BYTES).is_none());
        assert!(decoded.ends_at(usize::MAX, REL32_BYTES).is_none());
        assert!(decoded.ends_at(bytes.len(), REL32_BYTES).is_none());
        assert!(decoded.ends_at(2, REL32_BYTES).is_some());
    }

    #[test]
    fn field_cursor_matches_instruction_boundaries_in_both_directions() {
        let bytes = [0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0xe9, 0, 0, 0, 0];
        let mut buffer = Default::default();
        let row = Instructions::read(Arch::X86_64, &bytes, &mut buffer);
        let Instructions::X86(mut cursor) = row.fields() else {
            unreachable!()
        };
        let base = cursor.code[0].ip();
        let offsets = 0..=bytes.len();
        for at in offsets.clone().chain(offsets.rev()) {
            for width in [REL32_BYTES, IMM64_BYTES, REL32_BYTES] {
                let field = base + at as u64;
                let expected = cursor.code.iter().find(|instr| {
                    instr.ip() <= field && instr.next_ip() == field + width as u64
                });
                assert_eq!(cursor.ends_at(at, width).map(Instruction::ip), expected.map(Instruction::ip));
            }
        }
    }

    #[test]
    #[should_panic(expected = "not a movabs")]
    fn reject_value_field_across_instructions() {
        let bytes = [0x90; IMM64_BYTES];
        let mut buffer = Default::default();
        let decoded = Instructions::read(Arch::X86_64, &bytes, &mut buffer);
        check_value_field(&mut decoded.fields(), "invalid", 0, ABS64);
    }
}
