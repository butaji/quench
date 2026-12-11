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

/// The lane handler of opcode `OP`'s staged row at accumulator field `ACC` and site fact `FLAG`
/// (`generated_row!`, `generated_row.rs`). Its instances are many and large, and rustc keeps all
/// instances of one function in its module's codegen unit, so the body lives in `ROW_SHARDS` shard modules, a run of them per
/// staged step family (`row_shard`).
/// Only constant evaluation may call this (`generated_row!`): a compiled call would name every shard's instance.
pub(crate) const fn generated_row_handler<const OP: u16, const ACC: u8, const FLAG: u8>() -> Handler
{
    let shard_rows: [Handler; crate::dispatch_fast::ROW_SHARDS] = [
        generated_rows_0::generated_row::<OP, ACC, FLAG>,
        generated_rows_1::generated_row::<OP, ACC, FLAG>,
        generated_rows_2::generated_row::<OP, ACC, FLAG>,
        generated_rows_3::generated_row::<OP, ACC, FLAG>,
        generated_rows_4::generated_row::<OP, ACC, FLAG>,
        generated_rows_5::generated_row::<OP, ACC, FLAG>,
        generated_rows_6::generated_row::<OP, ACC, FLAG>,
        generated_rows_7::generated_row::<OP, ACC, FLAG>,
        generated_rows_8::generated_row::<OP, ACC, FLAG>,
        generated_rows_9::generated_row::<OP, ACC, FLAG>,
        generated_rows_10::generated_row::<OP, ACC, FLAG>,
        generated_rows_11::generated_row::<OP, ACC, FLAG>,
        generated_rows_12::generated_row::<OP, ACC, FLAG>,
        generated_rows_13::generated_row::<OP, ACC, FLAG>,
        generated_rows_14::generated_row::<OP, ACC, FLAG>,
        generated_rows_15::generated_row::<OP, ACC, FLAG>,
        generated_rows_16::generated_row::<OP, ACC, FLAG>,
        generated_rows_17::generated_row::<OP, ACC, FLAG>,
        generated_rows_18::generated_row::<OP, ACC, FLAG>,
        generated_rows_19::generated_row::<OP, ACC, FLAG>,
        generated_rows_20::generated_row::<OP, ACC, FLAG>,
        generated_rows_21::generated_row::<OP, ACC, FLAG>,
        generated_rows_22::generated_row::<OP, ACC, FLAG>,
        generated_rows_23::generated_row::<OP, ACC, FLAG>,
        generated_rows_24::generated_row::<OP, ACC, FLAG>,
        generated_rows_25::generated_row::<OP, ACC, FLAG>,
        generated_rows_26::generated_row::<OP, ACC, FLAG>,
        generated_rows_27::generated_row::<OP, ACC, FLAG>,
        generated_rows_28::generated_row::<OP, ACC, FLAG>,
        generated_rows_29::generated_row::<OP, ACC, FLAG>,
        generated_rows_30::generated_row::<OP, ACC, FLAG>,
        generated_rows_31::generated_row::<OP, ACC, FLAG>,
        generated_rows_32::generated_row::<OP, ACC, FLAG>,
        generated_rows_33::generated_row::<OP, ACC, FLAG>,
        generated_rows_34::generated_row::<OP, ACC, FLAG>,
        generated_rows_35::generated_row::<OP, ACC, FLAG>,
        generated_rows_36::generated_row::<OP, ACC, FLAG>,
        generated_rows_37::generated_row::<OP, ACC, FLAG>,
        generated_rows_38::generated_row::<OP, ACC, FLAG>,
        generated_rows_39::generated_row::<OP, ACC, FLAG>,
    ];
    shard_rows[crate::dispatch_fast::row_shard(&[OP], &[OP as u64, FLAG as u64, ACC as u64])]
}
/// The generated rows of the `this` sites the lane trusts (`trusted_this_row`): the same body, whose frame
/// trusts the activation's `this` as a direct object, which every lane binding of `this` checked once
/// (`dispatch_fast::note_lane_this`). Any requicken or sibling it takes is an untrusted row's.
pub(crate) mod trusted_this_rows {
    use super::super::*;
    const TRUSTS_THIS: bool = true;
    include!("../generated_row.rs");
}
// One codegen unit per shard: each module is the same body over the activation's untrusted `this`.
macro_rules! untrusted_row_shards {
    ($($shard:ident)*) => {$(
        mod $shard {
            use super::super::*;
            include!("../generated_row.rs");
        }
    )*};
}
untrusted_row_shards!(
    generated_rows_0 generated_rows_1 generated_rows_2 generated_rows_3 generated_rows_4 generated_rows_5
    generated_rows_6 generated_rows_7 generated_rows_8 generated_rows_9 generated_rows_10 generated_rows_11
    generated_rows_12 generated_rows_13 generated_rows_14 generated_rows_15 generated_rows_16 generated_rows_17
    generated_rows_18 generated_rows_19 generated_rows_20 generated_rows_21 generated_rows_22 generated_rows_23
    generated_rows_24 generated_rows_25 generated_rows_26 generated_rows_27 generated_rows_28 generated_rows_29
    generated_rows_30 generated_rows_31 generated_rows_32 generated_rows_33 generated_rows_34 generated_rows_35
    generated_rows_36 generated_rows_37 generated_rows_38 generated_rows_39
);
