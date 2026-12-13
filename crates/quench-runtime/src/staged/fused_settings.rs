//! The settings word of a fused record (`MODE_*`), its raw-result links, and the fused step
//! families (`FUSED_*`).

use super::*;

/// The runtime settings word of a fused record, `LaneInstruction::mode`. The fusion passes
/// (`fuse_rows`, `fuse_chains`, `fuse_target_backedges`, `update_fusion`) write it with the record's
/// handler, and the handler reads it at run time. A fused handler's const parameters are its step
/// family only (`FUSED_PLAIN`, `FUSED_WINDOW`, `FUSED_TARGET`) and its rows; the bits below are the
/// settings of one record of that family.
///
/// Bit 0 (`MODE_DEAD_FIRST`): a pair's `A` register write is skipped, which liveness proves.
pub const MODE_DEAD_FIRST: u64 = 1 << 0;
/// Bit 1 (`MODE_BACKWARD`): the record's jump is backward (its distance is not positive). A branch
/// table's direction is a const of its handler instead, so only other jumps read this bit.
pub const MODE_BACKWARD: u64 = 1 << 1;
/// Where the raw mask starts. Bit `RAW_SHIFT + k` set means link `k`'s double result stays raw
/// (`LaneFrame::raw_result`): a pair's `A` is link 0, and a pair's `B` or a chain's last link is
/// `CHAIN_RAW_OUT`. A raw result is read by the next link (or the next record) as a Number operand.
pub(crate) const RAW_SHIFT: u32 = 8;
/// The raw-mask bit `link` of a record's `mode`.
#[inline(always)]
pub const fn raw_bit(link: u8) -> u64 {
    1 << (RAW_SHIFT + link as u32)
}
/// The raw-mask bit of a chain's last link (a pair's `B`): its double result stays raw into the record
/// after the chain, or past the plain records between that name neither its register (`raw_out_link`),
/// where a Number binary row reads it (`fuse_chains`, `number_binary_row`). No in-chain link names it
/// (`chain_raw_links` names only links with a next link in the chain), so it is free at either length.
pub const CHAIN_RAW_OUT: u8 = 3;
/// The raw-out bit of a record: its last link's double result stays raw for the record after it. Only a
/// Number operator's last link takes it.
pub const MODE_RAW_OUT: u64 = raw_bit(CHAIN_RAW_OUT);
/// The raw mask of a chain record, the bits of its `mode` from `RAW_SHIFT`, for links `raw` (bit `k`).
#[inline]
pub const fn raw_mask_word(raw: u8) -> u64 {
    (raw as u64) << RAW_SHIFT
}
/// The row of a chain's last link (its last entry that is not `NO_LINK`).
#[inline]
pub const fn chain_last_row(chain: [u16; 4]) -> u16 {
    let [.., penultimate, last] = chain;
    if last == NO_LINK { penultimate } else { last }
}
/// The raw-mask bits `fuse_chains` may set for `chain`: `chain_raw_links`, plus `CHAIN_RAW_OUT` where the
/// chain's last link is a Number operator (its raw result may feed the record after the chain).
#[inline]
pub const fn chain_raw_eligible(chain: [u16; 4]) -> u8 {
    chain_raw_links(chain)
        | (if row_op(chain_last_row(chain)).keeps_raw_number() {
            1 << CHAIN_RAW_OUT
        } else {
            0
        })
}
/// The row of a Number binary operator (`JsDenotation::NumericBinary`): `Binary`, `NumericAdd`, `NumericMultiply`.
/// Its operands are read as Numbers (`numeric::binary_operation`), so a raw double operand is one. These
/// are the only rows a raw result (`MODE_RAW_OUT`) may feed: a Unary's operand reads as an int32 first.
pub const BINARY_ROW: u16 = Op::Binary as u16;
/// The truth jumps a `Binary` equality fuses with into one fixed-equality record (`FUSED_ROWS`' `Binary` pairs),
/// false-jump first: the lane names their rows from here, never by opcode.
pub const EQUALITY_JUMP_ROWS: [u16; 2] = [Op::JumpFalse as u16, Op::JumpTrue as u16];
/// The row of `NumericAdd`, a Number binary operator (see `BINARY_ROW`).
pub const NUMERIC_ADD_ROW: u16 = Op::NumericAdd as u16;
/// The row of `NumericMultiply`, a Number binary operator (see `BINARY_ROW`).
pub const NUMERIC_MULTIPLY_ROW: u16 = Op::NumericMultiply as u16;

/// Whether the result of a `FUSED_CHAINS` link may stay raw where the next link reads it: the next
/// link is a keyed element access (`keyed_element`), which reads its key as a Number, or both links
/// are Number operators (`keeps_raw_number`). Bit `k` is for link `k`; the last link and a link whose
/// next link is `NO_LINK` name none. `fuse_chains` also requires, per record, that the register is
/// read only there and dies after (or is overwritten by) the next link.
pub(crate) const fn chain_raw_links(chain: [u16; 4]) -> u8 {
    let mut mask = 0;
    let mut k = 0;
    while k < CHAIN_LINKS - 1 {
        if chain[k + 1] != NO_LINK && raw_result_link(row_op(chain[k]), row_op(chain[k + 1])) {
            mask |= 1 << k;
        }
        k += 1;
    }
    mask
}

/// The bits of `chain_raw_links` whose next link is a keyed element access, which take the key
/// rule: none, as no keyed link keeps a raw key (`raw_result_link`).
#[inline]
pub const fn chain_keyed_links(_chain: [u16; 4]) -> u8 {
    0
}

/// Whether `producer`'s result may stay raw in `consumer`, judged by meaning alone.
/// A keyed consumer is not one: its key guard wants an int32, which an integral raw double is not,
/// so a raw key would take the row's miss every time.
#[inline]
pub(super) const fn raw_result_link(producer: Op, consumer: Op) -> bool {
    producer.keeps_raw_number() && consumer.keeps_raw_number()
}

/// The absent fourth link of a three-link `FUSED_CHAINS` entry.
pub const NO_LINK: u16 = u16::MAX;
/// The opcode an absent chain link stands for, where its untaken branch still names `NO_LINK`.
pub const NO_LINK_OP: Op = Op::Nop;

/// `FUSED_ROWS` mode: both rows run in full, `A`'s result is written to its register.
pub const FUSED_PLAIN: u8 = 0;
/// `FUSED_ROWS` mode: `A`'s result register is dead after the pair, and `B` does not name it, so
/// the fused record skips `A`'s register write. A table mode, realized as the record's `MODE_DEAD_FIRST`
/// bit where liveness proves that (`fuse_rows`); otherwise the bit is clear. `B` must be a value row: a
/// jump's target liveness is not checked, so no jump pair names this mode.
pub const FUSED_DEAD_FIRST: u8 = 1;
/// `FUSED_ROWS` mode: `A` is a Number operator (`keeps_raw_number`) whose double result is written as
/// its raw double bits, not canonicalized to an int32 where integral (`LaneFrame::raw_result`). `B`
/// is a Number operator that reads `A`'s register, so it takes the raw double as its Number; `A`'s
/// register is dead after the pair, or `B` writes it. A table mode, realized as `raw_bit(0)` where
/// those hold (`fuse_rows`); otherwise the bit is clear. A raw register never reaches a store, a key or a jump.
pub const FUSED_RAW: u8 = 2;
/// The mode of a window pair or chain `fuse_rows` installs for a window local's (`FLAG_WINDOW`) first row: both
/// rows run at the window's flag, reading the window's locals. Not a table mode; `fuse_rows` names it.
pub const FUSED_WINDOW: u8 = 3;
/// The mode of a backward jump's record whose target run holds (`FUSED_TARGET` forms): the record runs,
/// in the one dispatch, the back edge's fuel check, then the target run, then continues at the test's
/// taken or fall-through edge. The target run is an optional prefix row (`FUSED_TARGET_PREFIX_ROWS`,
/// or none: `NO_LINK`) at the target, then a conditional test (`FUSED_TARGET_ROWS`) at the record
/// after the prefix (or at the target, with no prefix). The target record keeps its own row for every
/// other entry. Forms, by what precedes the back jump:
/// - a `FUSED_ROWS` pair whose second row is the jump (`fuse_target_backedges`): the pair, the jump and
///   the target run in one record. Subsumes `lane_inc_dec_loop` and `lane_inc_dec_small_loop` (an update
///   pair into a register or constant test), `lane_inc_dec_load_loop` (an update pair into a loaded bound
///   then its test), and an update pair into an update then its test;
/// - a lone back jump with no pair before it (`row_jump`'s target run, `lone_target_form`). Subsumes
///   `lane_jump_back_nullish` and `specialize_nullish_back_edges` (a nullish test), and
///   `lane_jump_back_update_small` for an update then a test directly;
/// - a lone back jump whose target run is a prefix row, a copy (`FUSED_TARGET_COPY_ROWS`) and the test
///   (`lone_copy_target_form`). The copy runs its register write as its own row does, so the test reads
///   the copied value from its register; the form is taken only where the test names the copy's
///   destination. Subsumes `lane_jump_back_update_small`'s copy-then-test variant.
///
/// The back edge's fuel check runs before the prefix, as the jump's own does (`take_jump`).
pub const FUSED_TARGET: u8 = 4;

/// The rows a back edge's target run may begin with (`FUSED_TARGET`): a plain local or capture read,
/// or an update, each a value row whose result the test after it reads. A target with no prefix is
/// the test itself (`NO_LINK`).
pub const FUSED_TARGET_PREFIX_ROWS: [u16; 3] =
    [LOAD_LOCAL_PLAIN_ROW, LOAD_CAPTURE_ROW, INC_DEC_ROW];

/// The row a back edge's target run may carry between its prefix row and its test (`FUSED_TARGET`'s second
/// prefix slot): a register copy (`Op::copies_register`), whose destination the test reads.
pub const FUSED_TARGET_COPY_ROWS: [u16; 1] = [MOVE_ROW];

const _: () = {
    let mut k = 0;
    while k < FUSED_TARGET_PREFIX_ROWS.len() {
        assert!(
            target_prefix(row_op(FUSED_TARGET_PREFIX_ROWS[k])),
            "a FUSED_TARGET_PREFIX_ROWS entry is not a target prefix"
        );
        k += 1;
    }
    let mut k = 0;
    while k < FUSED_TARGET_COPY_ROWS.len() {
        assert!(
            row_op(FUSED_TARGET_COPY_ROWS[k]).copies_register(),
            "a FUSED_TARGET_COPY_ROWS entry is not a register copy"
        );
        k += 1;
    }
};
