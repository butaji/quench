//! The solve proves each function's exits (`Solved::exits`): a function that only returns has no abrupt exit, one that
//! may throw out of itself has one, and one that always throws has no normal exit.

mod common;

use common::solved;

#[test]
fn a_function_that_only_returns_has_no_abrupt_exit() {
    let solved = solved("function f() { return 1; } f();", "f");
    assert!(solved.exits.normal.is_some(), "f returns normally");
    assert_eq!(solved.exits.abrupt, None);
}

#[test]
fn a_function_that_may_throw_has_an_abrupt_exit() {
    let solved = solved(
        "function g(x) { if (x) throw new Error('e'); return 1; } g(0);",
        "g",
    );
    assert!(solved.exits.abrupt.is_some(), "g may throw");
    assert!(solved.exits.normal.is_some(), "g may return");
}

#[test]
fn a_function_that_always_throws_has_no_normal_exit() {
    let solved = solved("function h() { throw 1; } h();", "h");
    assert_eq!(solved.exits.normal, None);
    assert!(solved.exits.abrupt.is_some(), "h throws");
}

#[test]
fn projected_numeric_rows_cannot_invent_an_exception() {
    for expression in [
        "Math.sqrt(9)",
        "Math.abs(x | 0)",
        "new Float32Array(3).byteLength",
    ] {
        let source = format!("function f(x) {{ return {expression}; }}");
        let exits = solved(&source, "f").exits;
        assert!(exits.normal.is_some(), "{expression}");
        assert_eq!(exits.abrupt, None, "{expression}");
    }
}

#[test]
fn unproved_coercions_and_invalid_lengths_keep_the_exception_edge() {
    for expression in ["Math.sqrt(x)", "new Uint8Array(-1)", "new Float32Array(x)"] {
        let source = format!("function f(x) {{ return {expression}; }}");
        assert!(solved(&source, "f").exits.abrupt.is_some(), "{expression}");
    }
}

#[test]
fn protected_predecessors_join_at_their_own_handler() {
    use quench_facts::thrown::Binding;
    let flow = solved(
        "function f(x, y) {
            if (x) throw 8;
            try { if (y) throw 1; throw false; } catch (e) { if (x) return e; }
            try { throw 2; } catch (e) { return e; }
        }",
        "f",
    );
    assert!(flow.exits.abrupt.is_some());
    assert!(flow.exits.normal.is_some());
    assert_eq!(flow.caught.len(), 2);
    assert_ne!(flow.caught[0].0, flow.caught[1].0);
    assert_eq!(flow.caught[0].1.binding(), Binding::Mixed);
    assert_eq!(flow.caught[1].1.binding(), Binding::Number);
}
