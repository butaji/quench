//! Register code agrees with the closure printer: a residual runs to the same value printed
//! either way, and its functions are printed as register code.

use crate::heap::Heap;
use crate::read::{print, read};
use crate::residual::compile::compile_program_with;
use crate::residual::exec::{Exit, State};
use crate::residual::{Leaves, run_main};
use crate::term::Store;

/// Runs `src` printed with register code (`regs`) or closures only: the printed value, and how
/// many functions are register code.
fn run(src: &str, regs: bool, leaves: Leaves) -> (String, usize) {
    let mut store = Store::new();
    let t = read(&mut store, src).expect("the residual reads");
    let mut heap = Heap::new();
    let program = compile_program_with(&store, &mut heap, t, false, leaves, regs).expect("the residual prints");
    let coded = program.funcs.iter().filter(|f| f.regs.is_some()).count();
    let mut state = State::new(heap);
    let value = match run_main(&program, &mut state) {
        Ok(v) => v,
        Err(flow) => match *flow {
            Exit::Abort(v) => v,
            _ => panic!("the residual faults"),
        },
    };
    let term = state.heap.to_term(value, &mut store);
    (print(&store, term), coded)
}

/// Self tail calls that permute their parameters (a swap, a 3-cycle, a shifted chain), a loop over cell loads and
/// stores, the hot heap rows, a generic row, and constants.
const FIXTURE: &str = "(do
    (define sq (fn (x) (* x x)))
    (define swap (fn (a b n) (if (<= n 0) (- a b) (swap b a (- n 1)))))
    (define rot (fn (a b c n) (if (<= n 0) (list a b c) (rot b c a (- n 1)))))
    (define sum (fn (c i acc) (if (< i 0) acc (sum c (- i 1) (+ acc (load c i))))))
    (define fill (fn (c i) (if (< i 0) c (do (store! c i (sq i)) (fill c (- i 1))))))
    (define chain (fn (a b c n) (if (<= n 0) (list a b c) (chain (+ a 1) a b (- n 1)))))
    (let ((c (alloc 4)))
      (let ((c2 (fill c 3)))
        (list (swap 1 2 3) (rot 1 2 3 4) (sum c2 3 1000000) (cell-len c2) (item (list 9 8 7) 1) (int? 3) (list? (list 1)) (chain 1 2 3 2)))))";

#[test]
fn register_code_agrees_with_closures() {
    for leaves in [Leaves::Call, Leaves::Inline] {
        let (closures, none) = run(FIXTURE, false, leaves);
        let (regs, coded) = run(FIXTURE, true, leaves);
        assert_eq!(none, 0);
        assert!(coded > 0, "the fixture's functions print as register code");
        assert_eq!(regs, closures);
        assert_eq!(closures, "(1 (2 3 1) 1000014 4 8 true true (3 2 1))");
    }
}

