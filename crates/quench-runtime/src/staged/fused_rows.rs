//! The adjacent opcode pairs one generated record runs (`FUSED_ROWS`).

use super::*;

use crate::bytecode::{ControlFlowLayout, InstructionField};

// Qualify paths here so downstream callbacks need no imports.
macro_rules! fused_pairs {
    ($d:tt; $(($a:ident, $b:ident)),+ $(,)?) => {
        /// Invoke a callback with every pair of opcode paths in FUSED_ROWS order.
        #[macro_export]
        macro_rules! with_fused_rows {
            ($d callback:ident) => {
                $d callback!($(($crate::bytecode::Op::$a, $crate::bytecode::Op::$b)),+,)
            };
        }
    };
}

#[macro_use]
#[path = "fused_pairs.rs"]
mod fused_pairs;

macro_rules! count_fused_rows {
    ($(($a:path, $b:path)),* $(,)?) => { [$(stringify!($a)),*].len() };
}

macro_rules! build_fused_rows {
    ($(($a:path, $b:path)),* $(,)?) => { [$(($a as u16, $b as u16, fusion_family($a, $b))),*] };
}

const FUSED_ROW_COUNT: usize = with_fused_rows!(count_fused_rows);

/// Whether a fused pair or chain whose head row is `head` is a window one: `head` is a local access row
/// (`local_access_row`, the rows a window's local takes its window row for).
pub const fn window_head(head: Op) -> bool {
    local_access_row(head).is_some()
}

/// The family of the pair `a`, `b`, derived from the rows' facts (`FUSED_ROWS`' family column):
/// `FUSED_WINDOW` where `window_head(a)`, `FUSED_RAW` where both rows are Number operators (`keeps_raw_number`),
/// else `FUSED_PLAIN`.
pub const fn fusion_family(a: Op, b: Op) -> u8 {
    if window_head(a) {
        FUSED_WINDOW
    } else if a.keeps_raw_number() && b.keeps_raw_number() {
        FUSED_RAW
    } else {
        FUSED_PLAIN
    }
}

/// The family of a pair's plain table record: a window pair's plain record is `FUSED_PLAIN`, as the table installs
/// the plain rows and the window pairs' table installs the window rows (`FUSED_WINDOW`).
pub const fn table_family(family: u8) -> u8 {
    if family == FUSED_WINDOW {
        FUSED_PLAIN
    } else {
        family
    }
}

/// How many `FUSED_ROWS` entries have family `family`.
pub const fn family_count(family: u8) -> usize {
    let mut count = 0;
    let mut pair = 0;
    while pair < FUSED_ROW_COUNT {
        if FUSED_ROWS[pair].2 == family {
            count += 1;
        }
        pair += 1;
    }
    count
}

/// The `FUSED_ROWS` indices of the entries with family `family`, in table order (`N` is `family_count`).
pub const fn family_indices<const N: usize>(family: u8) -> [usize; N] {
    let mut indices = [0; N];
    let mut pair = 0;
    let mut found = 0;
    while pair < FUSED_ROW_COUNT {
        if FUSED_ROWS[pair].2 == family {
            indices[found] = pair;
            found += 1;
        }
        pair += 1;
    }
    indices
}

/// Whether `op` is a move or a pure load: a register copy, a constant, a plain local, a capture or a Wasm memory load.
const fn is_move_or_load(op: Op) -> bool {
    op.copies_register()
        || op.traits().has(Traits::CONSTANT_LOAD)
        || op.traits().has(Traits::PLAIN_LOCAL_LOAD)
        || op.traits().has(Traits::CAPTURE_LOAD)
        || wasm_memory_load(op)
}

/// Whether the field `field` of `op` is a register or an operand (which may name one).
const fn reads_field(op: Op, field: InstructionField) -> bool {
    let layout = op.field_layout(field);
    layout.reads_register() || layout.is_operand_field()
}

/// Whether `op` may read a register: one of its three fields is a register or an operand.
const fn reads_a_register(op: Op) -> bool {
    reads_field(op, InstructionField::A)
        || reads_field(op, InstructionField::B)
        || reads_field(op, InstructionField::C)
}

/// Whether `op` is a jump or a branch by its row (`ControlFlowLayout`).
const fn jumps_or_branches(op: Op) -> bool {
    matches!(
        op.control_flow_layout(),
        ControlFlowLayout::Jump
            | ControlFlowLayout::ConditionalJump
            | ControlFlowLayout::BranchTable
    )
}

/// Whether the pair `a`, `b` is admissible by row facts: `b` reads a register `a` writes (`has_result_register`),
/// `b` is a jump or a branch, both are moves or pure loads, or `a` writes no register (a store) and `b` is a move or a
/// pure load, whose register effects `a` cannot disturb.
pub const fn fusion_rule(a: Op, b: Op) -> bool {
    (a.has_result_register() && reads_a_register(b))
        || jumps_or_branches(b)
        || (is_move_or_load(a) && is_move_or_load(b))
        || (!a.has_result_register() && is_move_or_load(b))
}

/// Whether every `FUSED_ROWS` entry is admitted by `fusion_rule`.
const fn every_pair_admitted() -> bool {
    let mut pair = 0;
    while pair < FUSED_ROW_COUNT {
        let (a, b, _) = FUSED_ROWS[pair];
        let (first, second) = (row_op(a), row_op(b));
        if !fusion_rule(first, second) {
            return false;
        }
        pair += 1;
    }
    true
}

const _: () = assert!(every_pair_admitted(), "a FUSED_ROWS pair fails fusion_rule");

/// The adjacent opcode pairs a tier runs as one generated record (`dispatch_fast::fused_rows`):
/// row `.0` then row `.1`, with no dispatch between them. Each is a pair of generated rows the
/// lane meets back to back in loops: a local store or a move then the loop's back jump, a local
/// read then the test on it. No flagged row (`LaneFields::FLAG_ROLE`) is a member.
///
/// Each entry is `(A, B, FAMILY)` with `FAMILY = fusion_family(A, B)`, one of the `FUSED_*` constants below. A
/// family is a table mode that `fuse_rows` realizes as the record's settings bits (`MODE_DEAD_FIRST`, `raw_bit(0)`),
/// not as an instance.
pub const FUSED_ROWS: [(u16, u16, u8); FUSED_ROW_COUNT] = with_fused_rows!(build_fused_rows);
