//! A source comment cannot opt out of the purity check. Count the remaining explicit
//! mutations in repository modules by form, so their number can only decrease.

pub use super::mutations::MUTATING;
use super::mutations::{self, Counts, scan};

/// Remaining writes and loops in the interpreters, compiler and specializer, in MUTATING order.
/// These are upper bounds on syntax, not a proof of effect freedom.
const LIMITS: &[(&str, Counts)] = &[
    ("qc/interp-core.qc", [0, 0, 0, 1, 0, 1]),
    (crate::js::COMPILE_SOURCE, [1, 0, 3, 0, 0, 0]),
    ("qc/js-interp.qc", [0, 7, 0, 37, 0, 0]),
    (crate::js::SCOPE_SOURCE, [4, 0, 12, 0, 0, 0]),
    ("qc/lua-interp.qc", [0, 3, 3, 1, 0, 1]),
    ("qc/mix-bta.qc", [101, 46, 61, 0, 0, 0]),
    ("qc/mix-fold.qc", [0, 0, 3, 0, 0, 0]),
    ("qc/mix-prelude.qc", [0, 0, 3, 1, 0, 4]),
    ("qc/mix-resolve.qc", [11, 4, 10, 0, 0, 0]),
    ("qc/mix-spec.qc", [33, 20, 33, 0, 0, 0]),
    ("qc/qc-interp.qc", [0, 2, 1, 1, 0, 2]),
];

/// Arbitrary input has no allowance. Generated compilers are checked by regeneration.
pub fn check(path: &str, text: &str) -> Result<(), String> {
    if matches!(path, super::boot::SEED_PATH | super::native::GEN_PATH) {
        return Ok(());
    }
    match LIMITS.iter().find(|(name, _)| *name == path) {
        Some((_, limits)) => scan(path, text.as_bytes(), *limits).map(drop),
        None => mutations::check(path, text),
    }
}

#[cfg(test)]
mod tests {
    /// The source name the checks report under.
    const SOURCE: &str = "qc/x.qc";

    use super::check;

    #[test]
    fn a_mutating_form_fails_naming_its_line() {
        let e = check(SOURCE, "(define (f x)\n  (set! x 1))").unwrap_err();
        assert!(e.starts_with(&format!("{SOURCE}:2: `set!` mutates")), "{e}");
    }

    #[test]
    fn comments_strings_and_longer_names_are_not_forms() {
        assert!(check(SOURCE, "; (set! x 1)\n(f \"(while)\" (set!-like 1) 'set!)").is_ok());
    }

    #[test]
    fn comments_and_whitespace_cannot_hide_writes() {
        for text in [";; legacy: mutates\n(set! x 1)", "( ; comment\n set! x 1)", "(  put! t k v)", "(set!;comment\n x 1)", "(put!(f) k v)", "(cell-set!'c 1)"] {
            assert!(check(SOURCE, text).is_err());
        }
        assert!(check("qc/gen/x.qc", "(while #t)").is_err());
    }

    #[test]
    fn remaining_counts_can_only_shrink() {
        for &(path, limits) in super::LIMITS {
            let text = std::fs::read(crate::root().join(path)).unwrap();
            let left = super::scan(path, &text, limits).unwrap();
            assert_eq!(left, [0; super::MUTATING.len()], "reduce {path} limits by {left:?}");
            assert_ne!(limits, [0; super::MUTATING.len()], "remove {path}");
        }
    }
}
