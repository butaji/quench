//! The metacircular interpreter (`dsl/interp.qc`) run from Rust: the booted machine
//! evaluates `(interp '<program> ())`, and the result must match the program's meaning.

use crate::dsl::boot;
use crate::eval::run;
use crate::read::print;

/// Runs `src` on a booted machine and prints its value.
fn run_booted(src: &str) -> String {
    let mut m = boot().unwrap_or_else(|(module, f)| panic!("boot {module}: {f:?}"));
    let v = run(&mut m, src).unwrap_or_else(|f| panic!("{src}: {f:?}"));
    print(&m.store, v)
}

#[test]
fn interpreter_runs_recursive_fib() {
    let src = "(interp '(do (define fib (fn (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2)))))) (fib 10)) ())";
    assert_eq!(run_booted(src), "55");
}

#[test]
fn interpreter_runs_delimited_continuations() {
    assert_eq!(run_booted("(interp '(reset (+ 1 (shift k (k (k 10))))) ())"), "12");
}
