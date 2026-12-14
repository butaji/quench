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
