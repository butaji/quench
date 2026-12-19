//! The expander's checks.

use super::expand_all;
use crate::block::{Blocks, Ref};
use crate::qc::reader::read_all;

/// `src` read and expanded into `b`.
fn expanded_in(b: &mut Blocks, src: &str) -> Result<Vec<Ref>, String> {
    let forms = read_all(b, src.as_bytes())?;
    let forms = b.items(forms.payload()).to_vec();
    expand_all(b, &forms)
}

fn expanded(src: &str) -> Result<Vec<Ref>, String> {
    expanded_in(&mut Blocks::default(), src)
}

/// `src` expanded, as text.
fn lowered(src: &str) -> String {
    let mut b = Blocks::default();
    let forms = expanded_in(&mut b, src).unwrap();
    let mut out = String::new();
    for f in forms {
        b.write(f, 0, &mut out);
        out.push(' ');
    }
    out
}

#[test]
fn a_pure_program_does_not_write() {
    assert!(expanded("(pure (define (sq x) (let ((y (* x x))) y)) (define (f t) (assoc t 1 (sq 2))))").is_ok());
    for (bad, why) in [
        ("(pure (define (f t) (put! t 1 2)))", "f writes with put!: make the updated table"),
        ("(pure (define (f x) (set! x 1)))", "f writes with set!"),
        ("(pure (define (f) (while #t 1)))", "f writes with while: recur"),
        ("(pure (cell-set! c 1))", "a top-level form writes with cell-set!"),
    ] {
        assert!(expanded(bad).unwrap_err().contains(why), "{bad}: {:?}", expanded(bad));
    }
    assert!(expanded("(pure (define (g x) x)) (define (f t) (put! t 1 2))").is_ok(), "the wrapper holds its forms only");
}

/// A unique value is updated in place, a shared one copied; a function consuming its argument
/// gets an in-place entry its unique callers use.
#[test]
fn unique_values_update_in_place() {
    let fill = lowered("(define (fill t i n) (if (> i n) t (fill (conj t i) (+ i 1) n))) (fill (list) 1 5)");
    assert!(fill.contains("(fill%u (list) 1 5)") && fill.contains("put!") && !fill.contains("(conj"), "{fill}");
    let shared = lowered("(let ((a (list 1 2)) (b (assoc a 1 9))) (get a 1))");
    assert!(shared.contains("(assoc a 1 9)") && !shared.contains("put!"), "{shared}");
    let fresh = lowered("(let ((a (assoc (table) 1 3))) (assoc a 1 4))");
    assert!(!fresh.contains("(assoc"), "{fresh}");
}
