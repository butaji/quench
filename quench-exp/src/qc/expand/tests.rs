//! The expander's checks.

use super::expand_all;
use crate::qc::reader::read_all;

fn expanded(src: &str) -> Result<Vec<crate::tree::Tree>, String> {
    expand_all(&read_all(src.as_bytes())?)
}

#[test]
fn a_pure_program_does_not_write() {
    assert!(expanded("(pure) (define (sq x) (let ((y (* x x))) y)) (define (f t) (assoc t 1 (sq 2)))").is_ok());
    for (bad, why) in [
        ("(pure) (define (f t) (put! t 1 2))", "f writes with put!: make the updated table"),
        ("(pure) (define (f x) (set! x 1))", "f writes with set!"),
        ("(pure) (define (f) (while #t 1))", "f writes with while: recur"),
        ("(pure) (cell-set! c 1)", "a top-level form writes with cell-set!"),
    ] {
        assert!(expanded(bad).unwrap_err().contains(why), "{bad}: {:?}", expanded(bad));
    }
    assert!(expanded("(define (f t) (put! t 1 2)) (pure) (define (g x) x)").is_ok(), "the marker holds what follows it");
}

/// A unique value is updated in place, a shared one copied; a function consuming its argument
/// gets an in-place entry its unique callers use.
#[test]
fn unique_values_update_in_place() {
    let lowered = |src: &str| format!("{:?}", expanded(src).unwrap());
    let fill = lowered("(define (fill t i n) (if (> i n) t (fill (conj t i) (+ i 1) n))) (fill (list) 1 5)");
    assert!(fill.contains("\"fill%u\"") && fill.contains("\"put!\"") && !fill.contains("\"conj\""), "{fill}");
    let shared = lowered("(let ((a (list 1 2)) (b (assoc a 1 9))) (get a 1))");
    assert!(shared.contains("\"assoc\"") && !shared.contains("\"put!\""), "{shared}");
    let fresh = lowered("(let ((a (assoc (table) 1 3))) (assoc a 1 4))");
    assert!(!fresh.contains("\"assoc\""), "{fresh}");
}
