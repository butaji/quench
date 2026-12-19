//! QuenchCode is pure: a source read from disk that writes state fails to load, naming the form.
//! A file that still mutates says so on its first line (`LEGACY`), as debt to delete; generated
//! residuals (`GENERATED`) are mix's output, pure once mix's output language is.

/// The forms that write state. A pure program threads the value, loops by a tail call, or writes
/// the guest heap through a typed heap prim.
pub const MUTATING: [&str; 6] = ["set!", "while", "put!", "cell-set!", "vector-set!", "global-set!"];
/// A file's first line, while it still mutates.
pub const LEGACY: &str = ";; legacy: mutates";
/// Where mix's residual programs are written.
pub const GENERATED: &str = "qc/gen/";

/// `Err` naming the first mutating form in `text` (the file at `path`) as `path:line`, unless the
/// file is generated or declares itself legacy.
pub fn check(path: &str, text: &str) -> Result<(), String> {
    if path.starts_with(GENERATED) || text.starts_with(LEGACY) {
        return Ok(());
    }
    match first_mutation(text.as_bytes()) {
        Some((line, form)) => Err(format!(
            "{path}:{line}: `{form}` mutates, and QuenchCode is pure: thread the value, loop by a tail call, or write the guest heap through a typed heap prim"
        )),
        None => Ok(()),
    }
}

/// The line and head of the first form in `src` whose head is in `MUTATING`, outside comments
/// and strings.
fn first_mutation(src: &[u8]) -> Option<(usize, &'static str)> {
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
                if let Some(form) = MUTATING.iter().find(|m| is_head(src, i + 1, m)) {
                    return Some((line, form));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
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
    i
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
    fn legacy_and_generated_files_still_load() {
        assert!(check(SOURCE, ";; legacy: mutates\n(set! x 1)").is_ok());
        assert!(check("qc/gen/x.qc", "(while #t)").is_ok());
    }
}
