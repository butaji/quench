//! The staged rules the native builders emit: each function is one rule over the machine
//! primitives, written once over the machine traits it uses. A builder (`Emit`, `Emitter`, `Body`)
//! calls these with itself as the machine; the rule's words are the primitives' words, so no
//! builder emits a primitive by hand. Every primitive call passes `Staged::WITNESS`.

use quench_edge::ShapeId;
use super::machine::{
    Binary, CallTarget, EntrySource, Lane, MachineAccess, MachineFlow, MachineScalar,
    Relation, SlowPath, Staged, Unary,
};
use super::wasm::Width;

/// A constant of `lane` whose bits are `bits`.
pub fn constant<M: MachineScalar>(m: &mut M, lane: Lane, bits: i64) -> M::Word {
    m.raw_const(Staged::WITNESS, lane, bits)
}

/// Two constants, each `(lane, bits)`, in order: the integer and float views of one register.
pub fn constant_pair<M: MachineScalar>(
    m: &mut M,
    first: (Lane, i64),
    second: (Lane, i64),
) -> (M::Word, M::Word) {
    let a = m.raw_const(Staged::WITNESS, first.0, first.1);
    let b = m.raw_const(Staged::WITNESS, second.0, second.1);
    (a, b)
}

/// `value` widened from i32 to the i64 lane.
pub fn zero_extend<M: MachineScalar>(m: &mut M, value: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), value)
}

/// `value` narrowed to the i32 lane.
pub fn narrow<M: MachineScalar>(m: &mut M, value: M::Word) -> M::Word {
    m.raw_unary(Staged::WITNESS, Unary::Narrow(Lane::I32), value)
}

/// A word of `lane` loaded from `base` `offset` bytes in, under `flags`.
pub fn load<M: MachineAccess>(
    m: &mut M,
    lane: Lane,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.raw_load(Staged::WITNESS, lane, flags, base, offset)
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

/// Leaves with `status`, and with a zero of `result` where the function has a result.
pub fn exit_with_status<M: MachineFlow>(m: &mut M, status: i64, result: Option<Lane>) {
    let status = m.raw_const(Staged::WITNESS, Lane::I64, status);
    let mut values = vec![status];
    if let Some(lane) = result {
        values.push(m.raw_const(Staged::WITNESS, lane, 0));
    }
    m.leave(Staged::WITNESS, &values);
}

/// Leaves with the status `word` narrowed to i32, the body's entry result.
pub fn leave_narrowed_status<M: MachineFlow>(m: &mut M, word: M::Word) {
    let status = narrow(m, word);
    m.leave(Staged::WITNESS, &[status]);
}

/// The address of the native global slot at `entry` bytes past the globals table, which `context`
/// holds at `table_offset`.
pub fn global_slot<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    context: M::Word,
    table_offset: i32,
    entry: i32,
) -> M::Word {
    let table = load(m, Lane::I64, flags, context, table_offset);
    load(m, Lane::I64, flags, table, entry)
}

/// The flag that the stack pointer is below the limit `context` holds at `limit_offset`.
pub fn stack_exhausted<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    context: M::Word,
    limit_offset: i32,
) -> M::Word {
    let stack_pointer = m.stack_pointer(Staged::WITNESS);
    let limit = load(m, Lane::I64, flags, context, limit_offset);
    m.raw_compare(
        Staged::WITNESS,
        Relation::UnsignedLess,
        stack_pointer,
        limit,
    )
}

/// The target `entry` declares, the word `offset` bytes from `base`.
pub fn entry_target<M: MachineAccess>(
    m: &mut M,
    entry: impl EntrySource,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> CallTarget<M::Word> {
    m.entry_target(Staged::WITNESS, entry, flags, base, offset)
}

/// A callout's call: its spilled words at `slot` (the arguments, then the result at
/// `result_offset`) with `context` and the `function` index, to `target` under `signature`.
/// Returns the status word and the result's address.
pub fn callout_call<M: MachineAccess>(
    m: &mut M,
    slot: M::Slot,
    result_offset: i32,
    signature: M::Signature,
    target: CallTarget<M::Word>,
    context: M::Word,
    function: i64,
) -> (M::Word, M::Word) {
    let args = m.slot_address(Staged::WITNESS, slot, 0);
    let out = m.slot_address(Staged::WITNESS, slot, result_offset);
    let function = m.raw_const(Staged::WITNESS, Lane::I64, function);
    let status = m.call_signature(
        Staged::WITNESS,
        signature,
        target,
        &[context, function, args, out],
    )[0];
    (status, out)
}

/// Spills a callout argument `value` into `slot` at `offset`, zero-extended from i32 where `widen`.
pub fn spill_argument<M: MachineAccess>(
    m: &mut M,
    slot: M::Slot,
    offset: i32,
    flags: M::Flags,
    value: M::Word,
    widen: bool,
) {
    let value = if widen { zero_extend(m, value) } else { value };
    let address = m.slot_address(Staged::WITNESS, slot, offset);
    m.raw_store(
        Staged::WITNESS,
        Lane::I64,
        flags,
        (value, false),
        address,
        0,
    );
}

/// The result word a callout left at `out`, narrowed to i32 where `narrow_result`.
pub fn callout_result<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    out: M::Word,
    narrow_result: bool,
) -> M::Word {
    let bits = load(m, Lane::I64, flags, out, 0);
    if narrow_result { narrow(m, bits) } else { bits }
}

/// The parameters of an entry, loaded from the argument words at `args` (one word each, `lanes`
/// giving each parameter's lane), narrowed to i32 where the lane is I32.
pub fn load_arguments<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    args: M::Word,
    word_bytes: i32,
    lanes: &[Lane],
) -> Vec<M::Word> {
    lanes
        .iter()
        .enumerate()
        .map(|(offset, lane)| {
            let raw = load(m, Lane::I64, flags, args, offset as i32 * word_bytes);
            if *lane == Lane::I32 {
                narrow(m, raw)
            } else {
                raw
            }
        })
        .collect()
}

/// A call of the body entered at `entry` plus `offset` bytes of `table` (a loaded word), with the
/// `arguments`, under `signature`: all of its results.
pub fn body_results<M: MachineAccess>(
    m: &mut M,
    signature: M::Signature,
    table: M::Word,
    flags: M::Flags,
    entry: impl EntrySource,
    offset: i32,
    arguments: &[M::Word],
) -> Vec<M::Word> {
    let target = m.entry_target(Staged::WITNESS, entry, flags, table, offset);
    m.call_signature(Staged::WITNESS, signature, target, arguments)
}

/// Stores the result `value` at `out`, zero-extended from i32 where `widen`.
pub fn store_result<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    out: M::Word,
    value: M::Word,
    widen: bool,
) {
    let value = if widen { zero_extend(m, value) } else { value };
    m.raw_store(Staged::WITNESS, Lane::I64, flags, (value, false), out, 0);
}

/// The lane of `value`.
pub fn lane<M: MachineScalar>(m: &mut M, value: M::Word) -> Lane {
    m.raw_lane(Staged::WITNESS, value)
}

/// `operation` on `a` and `b`.
pub fn binary<M: MachineScalar>(m: &mut M, operation: Binary, a: M::Word, b: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, operation, a, b)
}

/// `operation` on `a` and the immediate `bits` at `a`'s lane.
pub fn binary_imm<M: MachineScalar>(
    m: &mut M,
    operation: Binary,
    a: M::Word,
    bits: i64,
) -> M::Word {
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
pub fn compare_imm<M: MachineScalar>(
    m: &mut M,
    relation: Relation,
    a: M::Word,
    bits: i64,
) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, relation, a, bits)
}

/// `taken` where `cond` is nonzero, else `otherwise`.
pub fn select<M: MachineScalar>(
    m: &mut M,
    cond: M::Word,
    taken: M::Word,
    otherwise: M::Word,
) -> M::Word {
    m.raw_select(Staged::WITNESS, cond, taken, otherwise)
}

/// The address `offset` bytes into `slot`.
pub fn slot_address<M: MachineAccess>(m: &mut M, slot: M::Slot, offset: i32) -> M::Word {
    m.slot_address(Staged::WITNESS, slot, offset)
}

/// The address of the linked `symbol`.
pub fn symbol_address<M: MachineAccess>(m: &mut M, symbol: M::Symbol) -> M::Word {
    m.symbol_address(Staged::WITNESS, symbol)
}

/// The address of `slot` as a pointer of the `pointer` lane.
pub fn slot_pointer<M: MachineAccess>(m: &mut M, pointer: Lane, slot: M::Slot) -> M::Word {
    m.slot_pointer(Staged::WITNESS, pointer, slot)
}

/// The address of `symbol` as a pointer of the `pointer` lane.
pub fn symbol_pointer<M: MachineAccess>(m: &mut M, pointer: Lane, symbol: M::Symbol) -> M::Word {
    m.symbol_pointer(Staged::WITNESS, pointer, symbol)
}

/// Ends the block: no run reaches it (after a call that never returns).
pub fn unreachable<M: MachineFlow>(m: &mut M) {
    m.unreachable(Staged::WITNESS);
}

/// A call of the slow path `leaf` on `arguments`: its word.
pub fn call_leaf<M: MachineAccess>(
    m: &mut M,
    leaf: impl SlowPath,
    arguments: &[M::Word],
) -> M::Word {
    m.call_leaf(Staged::WITNESS, leaf, arguments)
}

/// A new block with no parameters, not yet entered.
pub fn new_block<M: MachineFlow>(m: &mut M) -> M::Block {
    m.new_block(Staged::WITNESS)
}

/// Continues building at `block`, whose every predecessor has been built.
pub fn enter<M: MachineFlow>(m: &mut M, block: M::Block) {
    m.enter(Staged::WITNESS, block);
}

/// Continues at `block` with `arguments` as its parameters.
pub fn goto<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments);
}

/// Leaves the function with `values`.
pub fn leave<M: MachineFlow>(m: &mut M, values: &[M::Word]) {
    m.leave(Staged::WITNESS, values);
}

/// A parameter of `lane` added to `block`: the word it holds once `block` is entered.
pub fn block_parameter<M: MachineFlow>(m: &mut M, block: M::Block, lane: Lane) -> M::Word {
    m.block_parameter(Staged::WITNESS, block, lane)
}

/// The widest span of shape ids one shape-set test covers by bitset, in 64-bit words.
const SHAPE_SET_WORDS: usize = 8;
const SHAPE_SET_WORD_BITS: u32 = u64::BITS;

/// Whether the 32-bit header word `shape` is one of `shapes` (sorted, non-empty): one
/// compare for one shape, a range check and a bit of a constant bitset over the span the
/// shapes cover, else a compare per shape. Flag bits above the shape id put a header outside
/// every span.
pub fn shape_in_set<M: MachineScalar>(m: &mut M, shape: M::Word, shapes: &[ShapeId]) -> M::Word {
    let (low, high) = (shapes[0].raw(), shapes[shapes.len() - 1].raw());
    let span = u64::from(high - low) + 1;
    if shapes.len() == 1 || span > SHAPE_SET_WORDS as u64 * u64::from(SHAPE_SET_WORD_BITS) {
        return any_shape_compare(m, shape, shapes);
    }
    bitset_membership(m, shape, shapes, low, span)
}

/// `shape` compared equal to each of `shapes` (non-empty), the comparisons or-ed together.
fn any_shape_compare<M: MachineScalar>(m: &mut M, shape: M::Word, shapes: &[ShapeId]) -> M::Word {
    let mut any: Option<M::Word> = None;
    for &known in shapes {
        let test = compare_imm(m, Relation::Equal, shape, i64::from(known.raw()));
        any = Some(match any {
            None => test,
            Some(any) => binary(m, Binary::Or, any, test),
        });
    }
    any.expect("a shape set is non-empty")
}

/// `shape` within the `span` of shape ids from `low` that `shapes` covers, and a bit of the
/// constant bitset of those `shapes` at its offset.
fn bitset_membership<M: MachineScalar>(
    m: &mut M,
    shape: M::Word,
    shapes: &[ShapeId],
    low: u32,
    span: u64,
) -> M::Word {
    let mut words = [0_u64; SHAPE_SET_WORDS];
    for &known in shapes {
        let offset = known.raw() - low;
        words[(offset / SHAPE_SET_WORD_BITS) as usize] |= 1 << (offset % SHAPE_SET_WORD_BITS);
    }
    let used = span.div_ceil(u64::from(SHAPE_SET_WORD_BITS)) as usize;
    let offset = binary_imm(m, Binary::Add, shape, -i64::from(low));
    let in_span = compare_imm(m, Relation::UnsignedLess, offset, span as i64);
    let offset = zero_extend(m, offset);
    let index = binary_imm(
        m,
        Binary::ShiftRightUnsigned,
        offset,
        i64::from(SHAPE_SET_WORD_BITS.trailing_zeros()),
    );
    let mut word = constant(m, Lane::I64, words[used - 1] as i64);
    for (position, &bits) in words[..used - 1].iter().enumerate().rev() {
        let here = compare_imm(m, Relation::Equal, index, position as i64);
        let bits = constant(m, Lane::I64, bits as i64);
        word = select(m, here, bits, word);
    }
    let bit = binary_imm(m, Binary::And, offset, i64::from(SHAPE_SET_WORD_BITS - 1));
    let bit = binary(m, Binary::ShiftRightUnsigned, word, bit);
    let bit = binary_imm(m, Binary::And, bit, 1);
    let member = compare_imm(m, Relation::NotEqual, bit, 0);
    binary(m, Binary::And, in_span, member)
}

/// An atomic load of the `lane` that `base` addresses.
pub fn atomic_load<M: MachineAccess>(
    m: &mut M,
    lane: Lane,
    flags: M::Flags,
    base: M::Word,
) -> M::Word {
    m.raw_atomic_load(Staged::WITNESS, lane, flags, base)
}

/// The `width` word `offset` bytes from `base` under `flags`.
pub fn load_word<M: MachineAccess>(
    m: &mut M,
    width: Width,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.load_word(Staged::WITNESS, width, flags, base, offset)
}

/// The `width` word `offset` bytes from `base` under `flags`.
pub fn load_word<M: MachineAccess>(
    m: &mut M,
    width: Width,
    flags: M::Flags,
    base: M::Word,
    offset: i32,
) -> M::Word {
    m.load_word(Staged::WITNESS, width, flags, base, offset)
}

/// Stores `value`, a word of its own lane, `offset` bytes from `base` under `flags`.
pub fn store_word<M: MachineAccess>(
    m: &mut M,
    flags: M::Flags,
    value: M::Word,
    base: M::Word,
    offset: i32,
) {
    m.store_word(Staged::WITNESS, flags, value, base, offset);
}

/// The address `offset` bytes into `slot`.
pub fn slot_address<M: MachineAccess>(m: &mut M, slot: M::Slot, offset: i32) -> M::Word {
    m.slot_address(Staged::WITNESS, slot, offset)
}

/// A call of the slow path `leaf` on `arguments`: its word.
pub fn call_leaf<M: MachineAccess>(m: &mut M, leaf: impl SlowPath, arguments: &[M::Word]) -> M::Word {
    m.call_leaf(Staged::WITNESS, leaf, arguments)
}

/// Continues building at `block`, whose every predecessor has been built.
pub fn enter<M: MachineFlow>(m: &mut M, block: M::Block) {
    m.enter(Staged::WITNESS, block);
}

/// Continues at `block` with `arguments` as its parameters.
pub fn goto<M: MachineFlow>(m: &mut M, block: M::Block, arguments: &[M::Word]) {
    m.goto(Staged::WITNESS, block, arguments);
}

/// Leaves the function with `values`.
pub fn leave<M: MachineFlow>(m: &mut M, values: &[M::Word]) {
    m.leave(Staged::WITNESS, values);
}
