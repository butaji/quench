//! Control transfers and selections of a closed function: the branches, jumps and returns its blocks end with,
//! the choice of a value by a test or an index, and the dispatch over a sealed class set. The rules are
//! `quench_runtime::staged::closed_numbers`; `unreachable` is the one Cranelift-only entry.
use super::*;
use crate::compiled::emit_machine::raw;
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::closed_numbers as staged;

/// Goes to `absent` where the pointer `word` is `null` (0) or `undefined` (`ValueLayout::UNDEFINED_WORD`), else to `present`.
pub fn branch_on_nullish(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    present: ir::Block,
    absent: ir::Block,
) {
    staged::branch_on_nullish(raw(builder), word, present, absent);
}

/// The value of `table` at the word `index` (in its bounds), selected without a branch.
pub fn chosen(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    table: &[ir::Value],
) -> ir::Value {
    staged::chosen(raw(builder), index, table)
}

/// `value` where `test` is not zero, else `otherwise`.
pub fn nonzero_or(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    value: ir::Value,
    otherwise: ir::Value,
) -> ir::Value {
    staged::nonzero_or(raw(builder), test, value, otherwise)
}

/// Goes to `below` where the int32 `index` is less than the int32 `bound` (signed), else to `past`.
pub fn branch_below(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    bound: ir::Value,
    below: ir::Block,
    past: ir::Block,
) {
    staged::branch_below(raw(builder), index, bound, below, past);
}

/// Goes to `block` with `arguments`.
pub fn jump(builder: &mut FunctionBuilder<'_>, block: ir::Block, arguments: &[ir::Value]) {
    staged::jump(raw(builder), block, arguments);
}

/// Goes to `then` with `arguments` where `test` is not zero, else to `otherwise`: a loop's back edge.
pub fn branch_with(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    (then, arguments): (ir::Block, &[ir::Value]),
    otherwise: ir::Block,
) {
    staged::branch_with(raw(builder), test, (then, arguments), otherwise);
}

/// Goes to `then` where `test` is not zero, else to `otherwise`.
pub fn branch(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    then: ir::Block,
    otherwise: ir::Block,
) {
    staged::branch(raw(builder), test, then, otherwise);
}

/// Returns `values` from the function.
pub fn ret(builder: &mut FunctionBuilder<'_>, values: &[ir::Value]) {
    staged::ret(raw(builder), values);
}

/// Ends a block after a call that never returns (the throw edge): no run reaches the trap. A trap is not a
/// machine primitive, so this stays the Cranelift entry (`Raw::unreachable`).
pub fn unreachable(builder: &mut FunctionBuilder<'_>) {
    raw(builder).unreachable();
}

/// Dispatches on the class word `word` of a sealed class set: to each case's block where the word is its
/// class, else to `last` (the set is exact, so the last class needs no test).
pub fn dispatch(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    cases: &[(u32, ir::Block)],
    last: ir::Block,
) {
    staged::dispatch(raw(builder), word, cases, last);
}

/// Goes on to `holds` where the edge's answer `asked` (0 or not) is `answer`, else to `differs`.
pub fn branch_on_answer(
    builder: &mut FunctionBuilder<'_>,
    asked: ir::Value,
    answer: bool,
    holds: ir::Block,
    differs: ir::Block,
) {
    staged::branch_on_answer(raw(builder), asked, answer, holds, differs);
}
