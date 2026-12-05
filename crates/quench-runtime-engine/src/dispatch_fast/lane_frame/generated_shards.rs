//! The generated row shards: `generated_row_handler` picks each row's shard module, whose body is `generated_row.rs`.

use super::*;

/// Whether a view can select accumulator field `acc` for opcode `op`'s record
/// (`accumulator_field`): a register field it reads, or the first register of its register pair.
pub(super) const fn accumulator_readable(op: Op, acc: u8) -> bool {
    let fields = quench_runtime::bytecode::InstructionField::ALL;
    let mut at = 0;
    while at < fields.len() {
        if fields[at].accumulator() == acc && op.field_layout(fields[at]).reads_register() {
            return true;
        }
        at += 1;
    }
    acc == ACC_PAIR && matches!(op.immediate_layout(), ImmediateLayout::RegisterPair)
}

/// The multipliers of `generated_row_shard`'s hash of the opcode and the site fact.
pub(super) const OP_HASH_MULTIPLIER: usize = 7;
pub(super) const FLAG_HASH_MULTIPLIER: usize = 3;
/// The first numeric shard module, and how many numeric shards there are after it.
pub(super) const NUMERIC_SHARD_BASE: usize = 16;
pub(super) const NUMERIC_SHARDS: usize = 4;
/// The shard modules of every other row.
pub(super) const GENERIC_SHARDS: usize = 16;

/// The shard module of `generated_row!(OP, ACC, FLAG)`'s body (`generated_rows_*`): 16 to 19 for a numeric row
/// (`numeric_row`), so an edit to the Number step recompiles only those units (its 75 rows were in all 16 beside
/// 1,224 others); every other row keeps its module, so its unit's inlining stays as it was.
pub(super) const fn generated_row_shard(op: u16, acc: u8, flag: u8) -> usize {
    let hash =
        op as usize * OP_HASH_MULTIPLIER + flag as usize * FLAG_HASH_MULTIPLIER + acc as usize;
    if crate::dispatch_fast::numeric_row(&[op]) {
        NUMERIC_SHARD_BASE + hash % NUMERIC_SHARDS
    } else {
        hash % GENERIC_SHARDS
    }
}

/// The lane handler of opcode `OP`'s staged row at accumulator field `ACC` and site fact `FLAG`
/// (`generated_row!`, `generated_row.rs`). Its instances are many and large, and rustc keeps all
/// instances of one function in its module's codegen unit, so the body lives in 20 shard modules.
/// Only constant evaluation may call this (`generated_row!`): a compiled call would name every shard's instance.
pub(crate) const fn generated_row_handler<const OP: u16, const ACC: u8, const FLAG: u8>() -> Handler
{
    match generated_row_shard(OP, ACC, FLAG) {
        0 => generated_rows_0::generated_row::<OP, ACC, FLAG>,
        1 => generated_rows_1::generated_row::<OP, ACC, FLAG>,
        2 => generated_rows_2::generated_row::<OP, ACC, FLAG>,
        3 => generated_rows_3::generated_row::<OP, ACC, FLAG>,
        4 => generated_rows_4::generated_row::<OP, ACC, FLAG>,
        5 => generated_rows_5::generated_row::<OP, ACC, FLAG>,
        6 => generated_rows_6::generated_row::<OP, ACC, FLAG>,
        7 => generated_rows_7::generated_row::<OP, ACC, FLAG>,
        8 => generated_rows_8::generated_row::<OP, ACC, FLAG>,
        9 => generated_rows_9::generated_row::<OP, ACC, FLAG>,
        10 => generated_rows_10::generated_row::<OP, ACC, FLAG>,
        11 => generated_rows_11::generated_row::<OP, ACC, FLAG>,
        12 => generated_rows_12::generated_row::<OP, ACC, FLAG>,
        13 => generated_rows_13::generated_row::<OP, ACC, FLAG>,
        14 => generated_rows_14::generated_row::<OP, ACC, FLAG>,
        15 => generated_rows_15::generated_row::<OP, ACC, FLAG>,
        16 => generated_rows_16::generated_row::<OP, ACC, FLAG>,
        17 => generated_rows_17::generated_row::<OP, ACC, FLAG>,
        18 => generated_rows_18::generated_row::<OP, ACC, FLAG>,
        _ => generated_rows_19::generated_row::<OP, ACC, FLAG>,
    }
}
/// The generated rows of the `this` sites the lane trusts (`trusted_this_row`): the same body, whose frame
/// trusts the activation's `this` as a direct object, which every lane binding of `this` checked once
/// (`dispatch_fast::note_lane_this`). Any requicken or sibling it takes is an untrusted row's.
pub(crate) mod trusted_this_rows {
    use super::super::*;
    const TRUSTS_THIS: bool = true;
    include!("../generated_row.rs");
}
mod generated_rows_0 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_1 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_2 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_3 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_4 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_5 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_6 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_7 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_8 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_9 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_10 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_11 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_12 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_13 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_14 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_15 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_16 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_17 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_18 {
    use super::super::*;
    include!("../generated_row.rs");
}
mod generated_rows_19 {
    use super::super::*;
    include!("../generated_row.rs");
}
