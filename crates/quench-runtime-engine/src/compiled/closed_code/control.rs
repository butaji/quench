//! Control transfers and selections of a closed function: the branches, jumps and returns its blocks end with,
//! the choice of a value by a test or an index, and the dispatch over a sealed class set.
use super::*;
use cranelift_codegen::ir::{InstBuilder, condcodes::IntCC};
use cranelift_frontend::FunctionBuilder;

/// Goes to `absent` where the pointer `word` is `null` (0) or `undefined` (`UNDEFINED_WORD`), else to `present`.
pub fn branch_on_nullish(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    present: ir::Block,
    absent: ir::Block,
) {
    let nullish = builder
        .ins()
        .icmp_imm_u(IntCC::UnsignedLessThanOrEqual, word, UNDEFINED_WORD);
    builder.ins().brif(nullish, absent, &[], present, &[]);
}

/// The value of `table` at the word `index` (in its bounds), selected without a branch.
pub fn chosen(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    table: &[ir::Value],
) -> ir::Value {
    let (first, rest) = table.split_first().expect("a table with a value");
    rest.iter().enumerate().fold(*first, |chosen, (at, value)| {
        let here = builder.ins().icmp_imm_s(IntCC::Equal, index, at as i64 + 1);
        builder.ins().select(here, *value, chosen)
    })
}

/// `value` where `test` is not zero, else `otherwise`.
pub fn nonzero_or(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    value: ir::Value,
    otherwise: ir::Value,
) -> ir::Value {
    builder.ins().select(test, value, otherwise)
}

/// Goes to `below` where the int32 `index` is less than the int32 `bound` (signed), else to `past`.
pub fn branch_below(
    builder: &mut FunctionBuilder<'_>,
    index: ir::Value,
    bound: ir::Value,
    below: ir::Block,
    past: ir::Block,
) {
    let is_below = builder.ins().icmp(IntCC::SignedLessThan, index, bound);
    builder.ins().brif(is_below, below, &[], past, &[]);
}

/// Goes to `block` with `arguments`.
pub fn jump(builder: &mut FunctionBuilder<'_>, block: ir::Block, arguments: &[ir::Value]) {
    let arguments: Vec<ir::BlockArg> = arguments.iter().copied().map(ir::BlockArg::Value).collect();
    builder.ins().jump(block, &arguments);
}

/// Goes to `then` with `arguments` where `test` is not zero, else to `otherwise`: a loop's back edge.
pub fn branch_with(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    (then, arguments): (ir::Block, &[ir::Value]),
    otherwise: ir::Block,
) {
    let arguments: Vec<ir::BlockArg> = arguments.iter().copied().map(ir::BlockArg::Value).collect();
    builder.ins().brif(test, then, &arguments, otherwise, &[]);
}

/// Goes to `then` where `test` is not zero, else to `otherwise`.
pub fn branch(
    builder: &mut FunctionBuilder<'_>,
    test: ir::Value,
    then: ir::Block,
    otherwise: ir::Block,
) {
    builder.ins().brif(test, then, &[], otherwise, &[]);
}

/// Returns `values` from the function.
pub fn ret(builder: &mut FunctionBuilder<'_>, values: &[ir::Value]) {
    builder.ins().return_(values);
}

/// Ends a block after a call that never returns (the throw edge): no run reaches the trap.
pub fn unreachable(builder: &mut FunctionBuilder<'_>) {
    let code = cranelift_codegen::ir::TrapCode::user(1)
        .unwrap_or(cranelift_codegen::ir::TrapCode::STACK_OVERFLOW);
    builder.ins().trap(code);
}

/// Dispatches on the class word `word` of a sealed class set: to each case's block where the word is its
/// class, else to `last` (the set is exact, so the last class needs no test).
pub fn dispatch(
    builder: &mut FunctionBuilder<'_>,
    word: ir::Value,
    cases: &[(u32, ir::Block)],
    last: ir::Block,
) {
    for (class, arm) in cases {
        let next = builder.create_block();
        let is = builder
            .ins()
            .icmp_imm_s(IntCC::Equal, word, i64::from(*class));
        builder.ins().brif(is, *arm, &[], next, &[]);
        builder.switch_to_block(next);
    }
    builder.ins().jump(last, &[]);
}

/// Goes on to `holds` where the edge's answer `asked` (0 or not) is `answer`, else to `differs`.
pub fn branch_on_answer(
    builder: &mut FunctionBuilder<'_>,
    asked: ir::Value,
    answer: bool,
    holds: ir::Block,
    differs: ir::Block,
) {
    let code = if answer {
        IntCC::Equal
    } else {
        IntCC::NotEqual
    };
    let wrong = builder.ins().icmp_imm_s(code, asked, 0);
    builder.ins().brif(wrong, differs, &[], holds, &[]);
}
