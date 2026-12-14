//! Control transfers and selections of a closed function: the branches, jumps and returns its blocks end with,
//! the choice of a value by a test or an index, and the dispatch over a sealed class set. The rules are
//! `quench_runtime::staged::closed_numbers` and `staged::emitted_words`.
use super::*;

use quench_emit::Builder;
use quench_runtime::staged::closed_numbers as staged;
use quench_runtime::staged::emitted_words;

/// Goes to `absent` where the pointer `word` is `null` (0) or `undefined` (`ValueLayout::UNDEFINED_WORD`), else to `present`.
pub fn branch_on_nullish(
    builder: &mut Builder<'_>,
    word: ir::Value,
    present: ir::Block,
    absent: ir::Block,
) {
    staged::branch_on_nullish(builder, word, present, absent);
}

/// The value of `table` at the word `index` (in its bounds), selected without a branch.
pub fn chosen(
    builder: &mut Builder<'_>,
    index: ir::Value,
    table: &[ir::Value],
) -> ir::Value {
    staged::chosen(builder, index, table)
}

/// `value` where `test` is not zero, else `otherwise`.
pub fn nonzero_or(
    builder: &mut Builder<'_>,
    test: ir::Value,
    value: ir::Value,
    otherwise: ir::Value,
) -> ir::Value {
    staged::nonzero_or(builder, test, value, otherwise)
}

/// Goes to `below` where the int32 `index` is less than the int32 `bound` (signed), else to `past`.
pub fn branch_below(
    builder: &mut Builder<'_>,
    index: ir::Value,
    bound: ir::Value,
    below: ir::Block,
    past: ir::Block,
) {
    staged::branch_below(builder, index, bound, below, past);
}

/// Goes to `block` with `arguments`.
pub fn jump(builder: &mut Builder<'_>, block: ir::Block, arguments: &[ir::Value]) {
    staged::jump(builder, block, arguments);
}

/// Goes to `then` with `arguments` where `test` is not zero, else to `otherwise`: a loop's back edge.
pub fn branch_with(
    builder: &mut Builder<'_>,
    test: ir::Value,
    (then, arguments): (ir::Block, &[ir::Value]),
    otherwise: ir::Block,
) {
    staged::branch_with(builder, test, (then, arguments), otherwise);
}

/// Goes to `then` where `test` is not zero, else to `otherwise`.
pub fn branch(
    builder: &mut Builder<'_>,
    test: ir::Value,
    then: ir::Block,
    otherwise: ir::Block,
) {
    staged::branch(builder, test, then, otherwise);
}

/// Returns `values` from the function.
pub fn ret(builder: &mut Builder<'_>, values: &[ir::Value]) {
    staged::ret(builder, values);
}

/// Ends a block after a call that never returns (the throw edge): no run reaches the trap.
pub fn unreachable(builder: &mut Builder<'_>) {
    emitted_words::unreachable(builder);
}

/// A new block for a rare path (a miss, a growth, a status exit), marked cold: its code is laid out after the hot code.
pub fn cold_block(builder: &mut Builder<'_>) -> ir::Block {
    let block = builder.create_block();
    builder.set_cold_block(block);
    block
}

/// Dispatches on the class word `word` of a sealed class set: to each case's block where the word is its
/// class, else to `last` (the set is exact, so the last class needs no test).
pub fn dispatch(
    builder: &mut Builder<'_>,
    word: ir::Value,
    cases: &[(u32, ir::Block)],
    last: ir::Block,
) {
    staged::dispatch(builder, word, cases, last);
}

/// Goes on to `holds` where the edge's answer `asked` (0 or not) is `answer`, else to `differs`.
pub fn branch_on_answer(
    builder: &mut Builder<'_>,
    asked: ir::Value,
    answer: bool,
    holds: ir::Block,
    differs: ir::Block,
) {
    staged::branch_on_answer(builder, asked, answer, holds, differs);
}
