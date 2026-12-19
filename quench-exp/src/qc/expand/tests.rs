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
