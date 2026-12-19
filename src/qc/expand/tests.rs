//! The expander's checks.

use super::expand_all;
use crate::block::{Blocks, Ref};
use crate::qc::reader::read_all;

/// `src` read and expanded into `b`.
fn expanded_in(b: &mut Blocks, src: &str) -> Vec<Ref> {
    let forms = read_all(b, src.as_bytes()).unwrap();
    let forms = b.items(forms.payload()).to_vec();
    expand_all(b, &forms, &[])
}

/// `src` expanded, as text.
fn lowered(src: &str) -> String {
    let mut b = Blocks::default();
    let forms = expanded_in(&mut b, src);
    let mut out = String::new();
    for f in forms {
        b.write(f, 0, &mut out);
        out.push(' ');
    }
    out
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

/// A function whose result comes out of a `cond` clause or a `let-values` body is unique, so the
/// table its caller threads on stays in place.
#[test]
fn cond_and_let_values_results_are_unique() {
    let src = "(define (push t v) (cond ((= v 0) t) (else (conj t v)))) \
               (define (two) (return 1 2)) \
               (define (step t) (let-values ((a b) (two)) (push t a))) \
               (define (run t n) (if (= n 0) t (run (step t) (- n 1)))) (run (list) 3)";
    let run = lowered(src);
    assert!(run.contains("(run%u (step%u t)") && !run.contains("(conj"), "{run}");
}

/// `letrec*` names shadow an outer unique value in their inits and body: no in-place update.
#[test]
fn letrec_names_shadow_unique_values() {
    let out = lowered("(define (f t) (letrec* ((t (list 1))) (assoc t 1 2)))");
    assert!(out.contains("(assoc t 1 2)"), "{out}");
}
