//! The miss route of each row: where a row goes when its frame cannot decide its step
//! (`Miss`), and the name loads a miss route reads (`NameLoad`).

use super::*;

/// Where a row goes when its frame cannot decide a step: the VM's general step, or, for a
/// capture access whose scopes the frame does not hold, the walk over the scopes from the
/// activation's environment (a read) or the store into the scope it finds (a write).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    General,
    /// A capture read the frame does not answer: the walk over the scopes, which requickens the
    /// record to the root binding it finds (`load_capture_walk_miss`).
    WalkScopes,
    /// A global-name store the frame does not hold (its hint misses): the name's first-run
    /// resolution, which resolves the store and holds the record on its row.
    StoreNameFirst,
    /// A comparison jump the frame leaves (a pair that is no Number relation or word test): the
    /// lane's comparison chain decides the relations it can without guest code, and keeps the
    /// operands' feedback (`binary_false_chain_miss`).
    CompareChain,
    /// A by-name load the frame does not answer: its first run resolves the name, and a later
    /// run whose binding misses takes that binding's residual (`NameLoad`).
    NameLoad(NameLoad),
}

/// The by-name loads a `LoadName` family row answers: a plain read, a call's read with its
/// receiver (`LoadNameCall`), and `typeof`'s read of an absent name as `undefined`
/// (`LoadNameTypeof`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameLoad {
    Read,
    Call,
    Typeof,
}

/// The by-name load `op` is, or `None` for any other opcode.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches the three by-name load opcodes to pick the NameLoad kind, deciding which name read a row is by hand.
// Delete by: a name-load field on the staged row (staged/meaning.rs) should answer this, so the match on the opcode goes away.
#[inline]
pub const fn name_load(op: Op) -> Option<NameLoad> {
    match op {
        Op::LoadName => Some(NameLoad::Read),
        Op::LoadNameCall => Some(NameLoad::Call),
        Op::LoadNameTypeof => Some(NameLoad::Typeof),
        _ => None,
    }
}

/// The row of `op`'s miss route (`Miss`).
// HAND-WRITTEN [dispatches per opcode or row]
// Why: maps each opcode to its miss route by hand, with its own arms for capture, name store and jump-compare rows.
// Delete by: the staged row's miss route should be a field set by staged/decode.rs, so this per-opcode match is no longer needed.
pub const fn miss(op: Op) -> Miss {
    match op {
        Op::LoadCapture => Miss::WalkScopes,
        Op::StoreName => Miss::StoreNameFirst,
        Op::JumpBinaryFalse => Miss::CompareChain,
        _ => match name_load(op) {
            Some(load) => Miss::NameLoad(load),
            None => Miss::General,
        },
    }
}
