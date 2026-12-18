use super::*;
use crate::bytecode::{Instr, Successors};

#[test]
fn a_word_solve_equals_the_wide_solve_it_stands_for() {
    let bit = RegisterSet::bit;
    // A loop that reads a register before writing it: the live sets need a second sweep.
    let transfers = [
        (bit(0), bit(1)),
        (bit(1), bit(2)),
        (RegisterSet::default(), RegisterSet::default()),
    ];
    let mut program = crate::Engine::specialize_unspecialized("", "wide-solve.js").unwrap();
    let function = &mut program.functions[0];
    function.code = vec![
        Instr::new(
            Op::Move,
            1,
            0,
            0,
            0,
        ),
        Instr::new(
            Op::Move,
            2,
            1,
            0,
            0,
        ),
        Instr::new(
            Op::Jump,
            0,
            0,
            0,
            0,
        ),
    ];
    for registers in [3, u64::BITS as u16, u64::BITS as u16 + 1] {
        function.registers = registers;
        let successors = Successors::of_code(function);
        assert_eq!(
            analyze_wide(function, &transfers, &successors),
            analyze_successors(function, &transfers, &successors),
            "{registers} registers"
        );
    }
}
