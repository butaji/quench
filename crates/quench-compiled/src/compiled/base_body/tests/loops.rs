//! Loops and their branches as rows of a body: a loop function, a root loop, while and conditional back edges, a dead parameter.

use super::*;

/// A loop function entered many times runs compiled and completes its activations there: as a
/// whole-function body, or inlined into the region of the top-level loop that calls it, which then
/// runs whole; it prints what the interpreter does.
#[test]
fn a_loop_function_runs_as_a_body() {
    let run = assert_tier_agrees_after(
        &[],
        "function f(a, b) { let s = 0; for (let i = 0; i < b; i++) s = s + a * i; return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k, 20)) | 0;
         print(t); print(f(3, 5)); print(f(0.5, 8)); print(f(2147483647, 3)); print(f('3', 4));",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let [runs, returns] = [Event::Entered, Event::Returned].map(|event| run.events.count(event));
    assert!(
        (runs > 100 && returns > 100) || ran_whole_in_a_region(&run),
        "the body ran {runs} times and completed {returns}, and no region ran whole: {:?}",
        run.events
    );
}

/// The same loop as `capture_reads_run_in_a_region` in a Script's root runs whole in the root's
/// loop region: the root's block bindings are registers, its global declarations environment
/// slots, and nothing leaves.
#[test]
fn a_script_root_loop_over_a_closure_runs_whole_in_a_region() {
    let run = assert_tier_agrees_after(
        &[],
        "function make(k) { return function (x) { return x * k + 1; }; }
         const f = make(3); let t = 0;
         for (let i = 0; i < 300; i++) t = (t + f(i)) | 0;
         print(t);",
        Tier::BJit,
        Expect::ENGAGED,
    );
    assert_eq!(run.events.count(Event::OsrLeft), 0);
    assert_eq!(run.events.count(Event::LeftAt), 0);
    assert!(run.events.count(Event::OsrEntered) >= 1);
}

/// A `while` loop whose test and back edge are rows runs in the body, as does the `ToNumeric` of
/// a postfix update's old value; one that is no Number leaves at it, and the interpreter converts.
#[test]
fn loops_and_to_numeric_run_in_a_body() {
    assert_bodies_never_leave(
        "function down(n) { let c = 0; while (n > 0) { c = c + n--; } return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + down(k % 7)) | 0;
         print(t);",
    );
    let (interpreted, compiled, _) = run_both(
        "function down(n) { let c = 0; while (n > 0) { c = c + n--; } return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + down(k % 7)) | 0;
         print(t); print(down('5')); print(down(null)); print(down(2.5));",
    );
    assert_eq!(interpreted, compiled);
}

/// Branches back that are conditional (`continue`, `do`-`while`) poll the interrupt flag and
/// print what the interpreter prints, in the callee's body or inlined into the caller's region.
#[test]
fn conditional_branches_back_print_what_the_interpreter_prints() {
    let run = assert_tier_agrees_after(
        &[],
        "function odds(n) { let i = 0, c = 0; do { i = i + 1; if (i < 3) continue; c = c + i; } while (i < n); return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + odds(k % 11 + 1)) | 0;
         print(t); print(odds(40));",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let runs = run.events.count(Event::Entered);
    assert!(
        runs > 100 || ran_whole_in_a_region(&run),
        "the body ran {runs} times and no region ran whole: {:?}",
        run.events
    );
}

/// A parameter dead at entry gets no entry guard: it may hold anything, and the body still runs.
#[test]
fn a_dead_parameter_is_not_guarded_at_entry() {
    assert_bodies_never_leave(
        "function f(a, junk) { junk = 1; return a + junk; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k, k % 2 ? 'x' : { y: 1 })) | 0;
         print(t);",
    );
}

