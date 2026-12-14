//! A predicate is consumed on its control edges, without a value temporary.

use quench_lua::compiler::compile_chunk;
use quench_runtime::bytecode::Op;

#[test]
fn a_conjunction_of_comparisons_branches_directly_to_the_shared_exit() {
    let program = compile_chunk(
        b"local function test(a,b,c) while a < b and b < c do a = a + 1 end return a end",
        "branches",
    )
    .unwrap();
    let function = program.function(1);
    let jumps: Vec<_> = function
        .instructions()
        .filter(|i| i.op() == Op::JumpBinaryFalse)
        .map(|i| i.jump_target())
        .collect();
    assert_eq!(jumps.len(), 2);
    assert_eq!(jumps[0], jumps[1]);
}
