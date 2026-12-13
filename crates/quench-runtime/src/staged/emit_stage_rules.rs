//! Staged rules of the u-jit projection: bodies of the Emit stage implementation, written once over the machine
//! traits, so only staged rules call machine primitives (`machine::Staged`).

use super::machine::{
    Binary, CallTarget, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Staged, Unary,
};
use super::region::Mutability;

/// The lane `value` holds.
pub fn lane<M: MachineScalar>(m: &mut M, value: M::Word) -> Lane {
    m.raw_lane(Staged::WITNESS, value)
}

/// The `lane` constant whose bits are `bits`.
pub fn constant<M: MachineScalar>(m: &mut M, lane: Lane, bits: i64) -> M::Word {
    m.raw_const(Staged::WITNESS, lane, bits)
}

/// `operation` on `a` and `b`.
pub fn binary<M: MachineScalar>(m: &mut M, operation: Binary, a: M::Word, b: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, operation, a, b)
}

/// `operation` on `a` and the immediate `bits` at `a`'s lane.
pub fn binary_imm<M: MachineScalar>(m: &mut M, operation: Binary, a: M::Word, bits: i64) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, operation, a, bits)
}

/// `operation` on `a`.
pub fn unary<M: MachineScalar>(m: &mut M, operation: Unary, a: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, operation, a)
}

/// The flag of `relation` on `a` and `b`.
pub fn compare<M: MachineScalar>(m: &mut M, relation: Relation, a: M::Word, b: M::Word) -> M::Word {
    m.raw_compare(Staged::WITNESS, relation, a, b)
}

/// The flag of `relation` on `a` and the immediate `bits` at `a`'s width.
pub fn compare_imm<M: MachineScalar>(m: &mut M, relation: Relation, a: M::Word, bits: i64) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, relation, a, bits)
}

/// `then` where `cond` is nonzero, else `otherwise`.
pub fn select<M: MachineScalar>(m: &mut M, cond: M::Word, then: M::Word, otherwise: M::Word) -> M::Word {
    m.raw_select(Staged::WITNESS, cond, then, otherwise)
}

/// The `lane` word `offset` bytes from `base` under `flags`.
pub fn load<M: MachineAccess>(
    m: &mut M,
    lane: Lane,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.raw_load(Staged::WITNESS, lane, flags, base, offset)
}

/// The `from` cell `offset` bytes from `base` under `flags`, extended into the lane `to`.
pub fn load_extended<M: MachineAccess>(
    m: &mut M,
    from: Lane,
    extend: Extend,
    to: Lane,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.raw_load_extended(Staged::WITNESS, from, extend, to, flags, base, offset)
}

/// The `lane` word `stored.0` (low bits) stored `offset` bytes from `base` under `flags`.
pub fn store<M: MachineAccess>(
    m: &mut M,
    lane: Lane,
    flags: M::Flags,
    stored: (M::Word, bool),
    base: M::Word,
    offset: i32,
) {
    m.raw_store(Staged::WITNESS, lane, flags, stored, base, offset);
}

/// A u32 word read at `offset` from `base`: a read-only word is a plain load then widened, so the egraph
/// merges and hoists it; a mutable one is a zero-extending load.
pub fn load_u32<M: MachineAccess>(
    m: &mut M,
    mutability: Mutability,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    match mutability {
        Mutability::Readonly => {
            let word = load(m, Lane::I32, flags, base, offset);
            unary(m, Unary::ZeroExtend(Lane::I64), word)
        }
        Mutability::Mutable => load_extended(m, Lane::I32, Extend::Zero, Lane::I64, flags, base, offset),
    }
}

/// `a` zero-extended from an i32 word to the i64 lane; a word of any other lane is `a`.
pub fn uextend32<M: MachineScalar>(m: &mut M, a: M::Word) -> M::Word {
    if lane(m, a) == Lane::I32 {
        unary(m, Unary::ZeroExtend(Lane::I64), a)
    } else {
        a
    }
}

/// `shape` as an i32 word: itself where it is one, else narrowed.
pub fn narrow_word<M: MachineScalar>(m: &mut M, shape: M::Word) -> M::Word {
    if lane(m, shape) == Lane::I32 {
        shape
    } else {
        unary(m, Unary::Narrow(Lane::I32), shape)
    }
}

/// `a` times the immediate `bits`: zero is a zero constant, a power of two on the i64 lane is a shift (which the
/// backend folds into the addressing mode of the access that follows), and any other immediate is a multiply.
pub fn mul_imm<M: MachineScalar>(m: &mut M, a: M::Word, bits: u64) -> M::Word {
    match (bits, lane(m, a)) {
        (0, _) => constant(m, Lane::I64, 0),
        (bits, Lane::I64) if bits.is_power_of_two() => {
            binary_imm(m, Binary::ShiftLeft, a, i64::from(bits.trailing_zeros()))
        }
        (bits, Lane::I64) => binary_imm(m, Binary::Mul, a, bits as i64),
        (bits, _) => {
            let v = constant(m, Lane::I64, bits as i64);
            binary(m, Binary::Mul, a, v)
        }
    }
}

/// A f64 word read as the double of its bits (`Unary::Bitcast`).
pub fn f64_from_bits<M: MachineScalar>(m: &mut M, bits: M::Word) -> M::Word {
    unary(m, Unary::Bitcast(Lane::F64), bits)
}

/// NaN is zero; the rest clamps to [0, 255] and rounds half to even (`nearest`) before the saturating conversion.
pub fn clamp_u8<M: MachineScalar>(m: &mut M, a: M::Word) -> M::Word {
    let zero = constant(m, Lane::F64, f64::from(u8::MIN).to_bits() as i64);
    let max = constant(m, Lane::F64, f64::from(u8::MAX).to_bits() as i64);
    let unordered = compare(m, Relation::FloatUnordered, a, a);
    let above = binary(m, Binary::FloatMax, a, zero);
    let clamped = binary(m, Binary::FloatMin, above, max);
    let rounded = unary(m, Unary::Nearest, clamped);
    let number = select(m, unordered, zero, rounded);
    unary(m, Unary::ToUnsignedSaturating(Lane::I32), number)
}

/// Continues at `block` with `arguments` as its parameters.
pub fn goto<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments);
}

/// Continues where `flag` is 0 and at `then` where it is nonzero, each with its arguments.
pub fn branch_if<M: MachineFlow>(
    m: &mut M,
    flag: M::Word,
    then: (M::Block, &[M::Word]),
    otherwise: (M::Block, &[M::Word]),
) {
    m.branch_if(Staged::WITNESS, flag, then, otherwise);
}

/// Leaves the function with `values`.
pub fn leave<M: MachineFlow>(m: &mut M, values: &[M::Word]) {
    m.leave(Staged::WITNESS, values);
}

/// A call of `entry` under `signature` on `arguments`: its first two results.
pub fn call_entry<M: MachineAccess>(
    m: &mut M,
    signature: M::Signature,
    entry: CallTarget<M::Word>,
    arguments: &[M::Word],
) -> (M::Word, M::Word) {
    let results = m.call_signature(Staged::WITNESS, signature, entry, arguments);
    (results[0], results[1])
}
