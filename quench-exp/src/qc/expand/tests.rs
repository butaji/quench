//! The expander's checks.

use super::effects::census;
use super::expand_all;
use crate::qc::reader::read_all;

crate::qc::native::qc_sources!(crate::qc::native::source_text, QC_TEXT);
crate::qc::native::lua_sources!(crate::qc::native::source_text, LUA_TEXT);

fn expanded(src: &str) -> Result<Vec<crate::tree::Tree>, String> {
    expand_all(&read_all(src.as_bytes())?)
}

#[test]
fn core_functions_may_not_write_or_allocate() {
    let ok = "(edge (define (push! t v) (put! t 1 v))) (define (sq x) (let ((y x)) (set! y (* y y)) y))";
    assert!(expanded(ok).is_ok());
    for bad in ["(edge) (define (f t) (put! t 1 2))", "(edge) (define (f) (list 1))", "(edge (define (g! t) (put! t 1 1))) (define (f t) (g! t))"] {
        assert!(expanded(bad).unwrap_err().contains("core function f"), "{bad}");
    }
}

#[test]
fn census_of_the_existing_programs() {
    for (name, src) in [("qc", QC_TEXT), ("lua", LUA_TEXT)] {
        let (edge, all) = census(&expand_all(&read_all(src.as_bytes()).unwrap()).unwrap());
        println!("{name}: {edge} of {all} functions are edge");
        assert!(edge <= all);
    }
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
