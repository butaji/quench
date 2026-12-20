/// The forms that write state. A pure program threads the value, loops by a tail call, or writes
/// the guest heap through a typed heap prim.
pub const MUTATING: [&str; 6] = ["set!", "while", "put!", "cell-set!", "vector-set!", "global-set!"];
pub(crate) type Counts = [usize; MUTATING.len()];

/// Expanded snippets and arbitrary input have no allowance for mutation.
pub(crate) fn check(path: &str, text: &str) -> Result<(), String> {
    scan(path, text.as_bytes(), [0; MUTATING.len()]).map(drop)
}

pub(crate) fn scan(path: &str, src: &[u8], mut left: Counts) -> Result<Counts, String> {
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
    src.get(at..end) == Some(name.as_bytes()) && !src.get(end).copied().is_some_and(super::reader::is_atom_byte)
}
