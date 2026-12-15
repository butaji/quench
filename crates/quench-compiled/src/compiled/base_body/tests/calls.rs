//! Calls a body makes: a native call in the middle, a script call, a leave inside a callee, recursion.

use super::*;

/// An instruction the interpreter runs in the middle of the function (a native call through the
/// helper row) continues the body, whose rows go on with the registers the call left.
#[test]
fn a_native_call_in_the_middle_continues_the_body() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function g(a, b) { let s = 0; for (let i = 0; i < b; i++) { s = s + a * i; } const m = Math.floor(s / 3); let r = m; for (let j = 0; j < 4; j++) r = r + j * a; return r + a; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + g(k, 9)) | 0;
         print(t); print(g(7, 11)); print(g(-5, 4)); print(g(1.5, 6));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}

/// A call of a script function, direct through its entry cell where its body exists and by the
/// helper row before, returns its result into the caller's register, which the caller's rows read.
#[test]
fn a_script_call_runs_in_a_body() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function sq(x) { return x * x; }
         function f(n) { let s = 0; for (let i = 0; i < n; i++) s = s + sq(i); return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 9)) | 0;
         print(t); print(f(12)); print(f(2.5));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the bodies ran {runs} times");
}

/// A callee that raises, or one that leaves inside, ends the caller's body as the interpreter's
/// run does: the same output and the same exception.
#[test]
fn a_leave_inside_a_callee_ends_the_callers_body() {
    let (interpreted, compiled, _) = run_both(
        "function pick(x) { if (x > 250) throw new Error('big ' + x); return x + 1; }
         function f(n) { let s = 0; for (let i = 0; i < n; i++) s = s + pick(i); return s; }
         let t = 0; for (let k = 0; k < 200; k++) t = (t + f(k % 9)) | 0;
         print(t);
         try { f(300); } catch (e) { print(e.message); }",
    );
    assert_eq!(interpreted, compiled);
}

/// Recursion: each activation is its own body run or interpreter run, and the results agree.
#[test]
fn recursion_prints_what_the_interpreter_prints() {
    let (interpreted, compiled, _) = run_both(
        "function fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }
         print(fib(22)); print(fib(5)); print(fib(1.5));",
    );
    assert_eq!(interpreted, compiled);
}
