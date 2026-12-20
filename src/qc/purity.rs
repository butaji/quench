//! A source comment cannot opt out of the purity check. Count the remaining explicit
//! mutations in repository modules by form, so their number can only decrease.

/// The forms that write state. A pure program threads the value, loops by a tail call, or writes
/// the guest heap through a typed heap prim.
pub const MUTATING: [&str; 6] = ["set!", "while", "put!", "cell-set!", "vector-set!", "global-set!"];
type Counts = [usize; MUTATING.len()];

/// Remaining writes and loops in the interpreters, compiler and specializer, in MUTATING order.
/// These are upper bounds on syntax, not a proof of effect freedom.
const LIMITS: &[(&str, Counts)] = &[
    ("qc/interp-core.qc", [0, 0, 0, 1, 0, 1]),
    (crate::js::COMPILE_SOURCE, [1, 0, 3, 0, 0, 0]),
    ("qc/js-interp.qc", [0, 7, 0, 44, 0, 0]),
    (crate::js::SCOPE_SOURCE, [4, 0, 12, 0, 0, 0]),
    ("qc/lua-interp.qc", [0, 3, 3, 1, 0, 1]),
    ("qc/mix-bta.qc", [109, 50, 62, 0, 0, 0]),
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
    let limits = LIMITS.iter().find(|(name, _)| *name == path)
        .map_or([0; MUTATING.len()], |(_, limits)| *limits);
    scan(path, text.as_bytes(), limits).map(drop)
}

fn scan(path: &str, src: &[u8], mut left: Counts) -> Result<Counts, String> {
    let (mut i, mut line) = (0, 1);
    while i < src.len() {
        match src[i] {
            b'\n' => line += 1,
            b';' => i = skip_until(src, i, b'\n') - 1,
            b'"' => {
                let end = string_end(src, i);
                line += src[i..end].iter().filter(|&&b| b == b'\n').count();
                i = end;
            }
            b'(' => {
                let mut at = i + 1;
                loop {
                    while src.get(at).is_some_and(u8::is_ascii_whitespace) {
                        line += usize::from(src[at] == b'\n');
                        at += 1;
                    }
                    if src.get(at) != Some(&b';') {
                        break;
                    }
                    at = skip_until(src, at, b'\n');
                }
                if let Some(k) = MUTATING.iter().position(|name| is_head(src, at, name)) {
                    if left[k] == 0 {
                        return Err(format!(
                            "{path}:{line}: `{}` mutates, and QuenchCode is pure: thread the value, loop by a tail call, or write the guest heap through a typed heap prim",
                            MUTATING[k]
                        ));
                    }
                    left[k] -= 1;
                }
                i = at - 1;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(left)
}

fn skip_until(src: &[u8], from: usize, b: u8) -> usize {
    src[from..].iter().position(|&c| c == b).map_or(src.len(), |p| from + p)
}

/// The index of the quote closing the string opened at `open`.
fn string_end(src: &[u8], open: usize) -> usize {
    let mut i = open + 1;
    while i < src.len() && src[i] != b'"' {
        i += 1 + usize::from(src[i] == b'\\');
    }
    i.min(src.len())
}

/// Whether `name` is the whole symbol starting at `at`.
fn is_head(src: &[u8], at: usize, name: &str) -> bool {
    let end = at + name.len();
    src.get(at..end) == Some(name.as_bytes()) && src.get(end).is_none_or(|&b| b.is_ascii_whitespace() || b == b')')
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
        for text in [";; legacy: mutates\n(set! x 1)", "( ; comment\n set! x 1)", "(  put! t k v)"] {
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
