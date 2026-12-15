//! The runs of three or four generated rows one record runs (`FUSED_CHAINS`), and the check that
//! every fused pair and chain joins rows of one representation.

use super::*;

/// Invokes `$callback!` with every fused chain `[l0, l1, l2, l3]` in index order (`FUSED_CHAINS`).
/// Both `FUSED_CHAINS` and `dispatch_fast`'s install table expand from this single list.
#[macro_export]
macro_rules! with_fused_chains {
    ($callback:ident) => {
        $callback!(
            // The loop latch consumes the store's continuation, including the fuel edge.
            [$crate::bytecode::Op::LoadConst as u16, $crate::bytecode::Op::SetIndex as u16, $crate::bytecode::Op::CountedLoopStep as u16, $crate::staged::NO_LINK],
            // A local or capture read, then a register comparison, then its branch. Subsumes the value
            // jump of `specialize_value_jumps` (`lane_value_jump`) after a read.
            [$crate::bytecode::Op::LoadLocalPlain as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::JumpFalse as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::LoadLocalPlain as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::JumpTrue as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::LoadCapture as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::JumpFalse as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::LoadCapture as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::JumpTrue as u16, $crate::staged::NO_LINK],
            // An i32 load, an i32 operator on the loaded value, then the i32 store of its result.
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Add as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Subtract as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Multiply as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32And as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Or as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Xor as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32ShiftLeft as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32ShiftRightSigned as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32ShiftRightUnsigned as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Equal as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32NotEqual as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32LessSigned as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32LessUnsigned as u16, $crate::bytecode::Op::WasmI32Store as u16, $crate::staged::NO_LINK],
            // An i32 add of a constant, an f64 load at its sum, then an f64 operator on the loaded value.
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmF64Load as u16, $crate::bytecode::Op::WasmF64Binary as u16, $crate::staged::NO_LINK],
            // `c = (c + 1) | 0` of a capture: its read, the operator, the truncation, then the store.
            // Subsumes the int32 capture update (`specialize_capture_updates`, `lane_update_capture_int32`).
            [$crate::bytecode::Op::LoadCapture as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::StoreCapture as u16],
            // `c = c + x` / `c -= x` of a capture: its read, the numeric operation, then the store. Subsumes
            // the untruncated capture update (`specialize_capture_updates`, `lane_store_capture_load`).
            [$crate::bytecode::Op::LoadCapture as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::StoreCapture as u16, $crate::staged::NO_LINK],
            // A move pair then the unconditional jump after it (a parallel copy at a loop's latch).
            [$crate::bytecode::Op::Move as u16, $crate::bytecode::Op::Move as u16, $crate::bytecode::Op::Jump as u16, $crate::staged::NO_LINK],
            // `(c ± k) & m` then an immediate comparison jump on the masked value (`c - '0'` digit tests).
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32EqualImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32NotEqualImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32LessUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32LessEqualUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32GreaterUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32AddImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32GreaterEqualUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32EqualImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32NotEqualImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32LessUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32LessEqualUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32GreaterUnsignedImmediate as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32SubtractImmediate as u16, $crate::bytecode::Op::WasmI32AndImmediate as u16, $crate::bytecode::Op::WasmJumpI32GreaterEqualUnsignedImmediate as u16, $crate::staged::NO_LINK],
            // Two i32 loads of one width, whose values one i32 operator combines.
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Add as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Load as u16, $crate::bytecode::Op::WasmI32Multiply as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load16S as u16, $crate::bytecode::Op::WasmI32Load16S as u16, $crate::bytecode::Op::WasmI32Multiply as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load16U as u16, $crate::bytecode::Op::WasmI32Load16U as u16, $crate::bytecode::Op::WasmI32Multiply as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::WasmI32Load8U as u16, $crate::bytecode::Op::WasmI32Load8U as u16, $crate::bytecode::Op::WasmI32Add as u16, $crate::staged::NO_LINK],
            // `a[++i + K]`: the update, the keyed read it indexes, then the Number operation on the read.
            // Subsumes `specialize_updated_index_operators` (`lane_update_get_index_operator`).
            [$crate::bytecode::Op::IncDec as u16, $crate::bytecode::Op::GetIndex as u16, $crate::bytecode::Op::Binary as u16, $crate::staged::NO_LINK],
            // `heap[(p + K) >> S]` and `heap[p + K]`: the address sum, its shift, then the element read or
            // store it addresses.
            [$crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::GetIndex as u16, $crate::staged::NO_LINK],
            [$crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::Binary as u16, $crate::bytecode::Op::SetIndex as u16, $crate::staged::NO_LINK],
            // `mem[x] op= v` on f64: the load, the f64 operator on the loaded value, then the f64 store of its
            // result. Subsumes `lane_f64_update` (`FloatPairs::UPDATES`).
            [$crate::bytecode::Op::WasmF64Load as u16, $crate::bytecode::Op::WasmF64Binary as u16, $crate::bytecode::Op::WasmF64Store as u16, $crate::staged::NO_LINK],
        )
    };
}

macro_rules! count_fused_chains {
    ($([$l0:expr, $l1:expr, $l2:expr, $l3:expr]),* $(,)?) => { [$(stringify!($l0)),*].len() };
}

macro_rules! build_fused_chains {
    ($([$l0:expr, $l1:expr, $l2:expr, $l3:expr]),* $(,)?) => { [$([$l0, $l1, $l2, $l3]),*] };
}

const FUSED_CHAIN_COUNT: usize = with_fused_chains!(count_fused_chains);

/// Runs of three or four generated rows the lane runs as one record (`chain_rows`): each
/// entry's links in record order, `NO_LINK` padding a three-link chain. Only the last link may
/// be a jump. A chain at a record wins over a `FUSED_ROWS` pair there. A link whose result only the
/// next link reads, and dies there, keeps its double result raw where `chain_raw_links` allows it
/// (the record's raw mask, `staged::raw_bit`).
pub const FUSED_CHAINS: [[u16; 4]; FUSED_CHAIN_COUNT] = with_fused_chains!(build_fused_chains);

/// The family of chain `chain`, derived from its head row as `fusion_family` derives a pair's: `FUSED_WINDOW`
/// where `window_head` holds, else `FUSED_PLAIN` (a chain has no raw family, its links are boxed or raw by row).
pub const fn chain_family(chain: [u16; 4]) -> u8 {
    if window_head(row_op(chain[0])) { FUSED_WINDOW } else { FUSED_PLAIN }
}

/// How many `FUSED_CHAINS` entries have family `family` (`chain_family`).
pub const fn chain_family_count(family: u8) -> usize {
    let mut count = 0;
    let mut chain = 0;
    while chain < FUSED_CHAIN_COUNT {
        if chain_family(FUSED_CHAINS[chain]) == family {
            count += 1;
        }
        chain += 1;
    }
    count
}

/// The `FUSED_CHAINS` indices of the entries with family `family`, in table order (`N` is `chain_family_count`).
pub const fn chain_family_indices<const N: usize>(family: u8) -> [usize; N] {
    let mut indices = [0; N];
    let mut chain = 0;
    let mut found = 0;
    while chain < FUSED_CHAIN_COUNT {
        if chain_family(FUSED_CHAINS[chain]) == family {
            indices[found] = chain;
            found += 1;
        }
        chain += 1;
    }
    indices
}

/// Whether every `FUSED_ROWS` pair and `FUSED_CHAINS` chain joins rows of one representation
/// (`raw_representation`): a raw word is not a boxed value, so no fused record mixes them.
/// The links a fused chain's record holds: `FUSED_CHAINS` rows and `chain` arguments are this long.
pub(super) const CHAIN_LINKS: usize = quench_rows::image::CHAIN_LINKS;

pub(super) const fn fused_links_share_representation() -> bool {
    let mut pair = 0;
    while pair < FUSED_ROWS.len() {
        let (a, b, _) = FUSED_ROWS[pair];
        match (Op::from_index(a as usize), Op::from_index(b as usize)) {
            (Some(a), Some(b)) => {
                if raw_representation(a) != raw_representation(b) {
                    return false;
                }
            }
            _ => return false,
        }
        pair += 1;
    }
    let mut chain = 0;
    while chain < FUSED_CHAINS.len() {
        let links = FUSED_CHAINS[chain];
        let mut link = 0;
        let mut first: Option<bool> = None;
        while link < CHAIN_LINKS {
            if links[link] != NO_LINK {
                let Some(op) = Op::from_index(links[link] as usize) else {
                    return false;
                };
                let raw = raw_representation(op);
                match first {
                    None => first = Some(raw),
                    Some(earlier) => {
                        if earlier != raw {
                            return false;
                        }
                    }
                }
            }
            link += 1;
        }
        chain += 1;
    }
    true
}
const _: () = assert!(
    fused_links_share_representation(),
    "a fused pair or chain mixes raw and boxed rows"
);
