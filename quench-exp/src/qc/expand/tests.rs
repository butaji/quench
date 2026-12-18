//! The expander's checks.

use super::effects::census;
use super::expand_all;
use crate::block::{Blocks, Ref};
use crate::qc::reader::read_all;

crate::qc::native::qc_sources!(crate::qc::native::source_text, QC_TEXT);
crate::qc::native::lua_sources!(crate::qc::native::source_text, LUA_TEXT);

/// `src` read and expanded into `b`.
fn expanded_in(b: &mut Blocks, src: &str) -> Result<Vec<Ref>, String> {
    let forms = read_all(b, src.as_bytes())?;
    let forms = b.items(forms.payload()).to_vec();
    expand_all(b, &forms)
}

fn expanded(src: &str) -> Result<Vec<Ref>, String> {
    expanded_in(&mut Blocks::default(), src)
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
        let mut b = Blocks::default();
        let forms = expanded_in(&mut b, src).unwrap();
        let (edge, all) = census(&b, &forms);
        println!("{name}: {edge} of {all} functions are edge");
        assert!(edge <= all);
    }
}
