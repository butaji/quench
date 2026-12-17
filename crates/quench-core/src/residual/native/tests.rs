//! A residual printed with and without native code runs to the same value.

use crate::heap::Heap;
use crate::read::{print, read};
use crate::residual::exec::{Exit, State};
use crate::residual::{Leaves, compile_program, run_main};
use crate::term::Store;

/// Runs `src` (a residual program) printed closure-only and printed natively: the two results,
/// and how many functions went native.
fn run_both(src: &str) -> (String, String, usize) {
    let mut store = Store::new();
    let t = read(&mut store, src).expect("the residual reads");
    let mut results = Vec::new();
    let mut natives = 0;
    for native in [false, true] {
        let mut heap = Heap::new();
        let program = compile_program(&store, &mut heap, t, native, Leaves::Inline).expect("the residual prints");
        let mut state = State::new(heap);
        let value = match run_main(&program, &mut state) {
            Ok(v) => v,
            Err(flow) => match *flow {
                Exit::Abort(v) => v,
                _ => panic!("the residual faults"),
            },
        };
        let term = state.heap.to_term(value, &mut store);
        results.push(print(&store, term));
        natives = program.native.count.get();
    }
    let native_result = results.pop().expect("two runs");
    let closure_result = results.pop().expect("two runs");
    (closure_result, native_result, natives)
}

#[test]
fn summing_loop_prints_natively_and_agrees() {
    let src = "(do (define sum (fn (i acc n) (if (< n i) acc (sum (+ i 1) (+ acc i) n)))) (sum 1 0 3000))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(closure, "4501500");
    assert_eq!(native, closure);
    assert_eq!(natives, 1);
}

#[test]
fn a_loop_calling_straight_line_functions_agrees() {
    let src = "(do
        (define sq (fn (x) (* x x)))
        (define mix (fn (a b) (let ((c (band (shl a 3) 255)) (d (bor c (shr b 2)))) (+ (sq d) (- a b)))))
        (define loop (fn (i acc) (if (<= i 0) acc (loop (- i 1) (+ acc (mix i acc))))))
        (loop 3000 1))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(native, closure);
    // The printer inlines `sq` and `mix` (leaves) into the loop: only the loop is a body.
    assert_eq!(natives, 1);
}

#[test]
fn a_shift_in_a_loop_deoptimizes_and_agrees() {
    let src = "(do (define f (fn (i) (if (< i 0) (shift k 9) (f (- i 1))))) (reset (f 5)))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(closure, "9");
    assert_eq!(native, closure);
    // Five calls: cold, never compiled.
    assert_eq!(natives, 0);
}

#[test]
fn a_loop_calling_a_closure_function_deoptimizes_and_agrees() {
    let src = "(do (define k (fn (x) (shift q 1))) (define h (fn (i acc) (if (< i 1) acc (h (- i 1) (+ acc (k i)))))) (reset (h 3 0)))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(closure, "1");
    assert_eq!(native, closure);
    assert_eq!(natives, 0);
}

#[test]
fn a_result_wider_than_a_word_falls_back_and_agrees() {
    let src = "(do (define wide (fn (x) (* x 65536))) (wide 1099511627776))";
    let (closure, native, _) = run_both(src);
    assert_eq!(native, closure);
}

#[test]
fn a_non_integer_argument_falls_back_and_agrees() {
    let src = "(do (define k (fn (x) (if (< 0 1) 7 x))) (k (quote ())))";
    let (closure, native, _) = run_both(src);
    assert_eq!(closure, "7");
    assert_eq!(native, closure);
}

#[test]
fn a_body_that_is_not_integer_code_stays_printed() {
    let src = "(do (define s (fn (x) (+ x \"a\"))) (define t (fn (x) (if (eq x 1) 1 2))) (t 1))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(native, closure);
    assert_eq!(natives, 0);
}

#[test]
fn a_hot_loop_that_shifts_at_its_last_call_agrees() {
    // `k` shifts only at x = 1, the loop's last call: the hot loop runs native until then.
    let src = "(do (define k (fn (x) (if (< x 2) (shift q 7) x))) (define h (fn (i acc) (if (< i 1) acc (h (- i 1) (+ acc (k i)))))) (reset (h 3000 0)))";
    let (closure, native, _) = run_both(src);
    assert_eq!(closure, "7");
    assert_eq!(native, closure);
}

#[test]
fn int_and_list_predicates_inline_and_fall_back_and_agree() {
    // `int?` of an integer and `list?` of nil are inline; `list?` of a tuple takes the row.
    let src = "(do (define g (fn (i acc) (if (< i 1) acc (g (- i 1) (+ acc (+ (if (int? i) 1 0) (+ (if (list? (quote ())) 10 0) (if (list? (list i i)) 100 0)))))))) (g 2000 0))";
    let (closure, native, natives) = run_both(src);
    assert_eq!(closure, "222000");
    assert_eq!(native, closure);
    assert_eq!(natives, 1);
}
