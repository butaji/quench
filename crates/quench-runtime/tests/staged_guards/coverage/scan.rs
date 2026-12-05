//! Source scanning helpers of the coverage tests: identifiers, the code of a file without its
//! comments or test modules, and the files under a directory.

use std::path::Path;

/// Whether `c` can be part of a Rust identifier.
pub(super) fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The identifier that follows `at` in `code`.
pub(super) fn ident_at(code: &str, at: usize) -> &str {
    let end = code[at..]
        .find(|c: char| !ident_char(c))
        .map_or(code.len(), |n| at + n);
    &code[at..end]
}

/// Whether `file` (relative to `src`) holds only tests: a `tests` or `*_tests` module file or directory.
pub(super) fn is_test_file(file: &str) -> bool {
    file.split('/')
        .map(|part| part.strip_suffix(".rs").unwrap_or(part))
        .any(|part| part == "tests" || part.ends_with("_tests"))
}

pub(super) fn src_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// `path` relative to `root`, with `/` separators.
pub(super) fn relative_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every file under `root/directory`, as paths relative to `root`.
pub(super) fn files_under(root: &Path, directory: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.join(directory)];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(relative_name(root, &path));
            }
        }
    }
    found
}

/// The code of `source` before its first `#[cfg(test)]` module, without its comment lines: an
/// opcode named in a comment is no knowledge of it.
pub(super) fn code_lines(source: &str) -> String {
    source
        .split("#[cfg(test)]\nmod ")
        .next()
        .unwrap()
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `source` up to its first inline test module (`#[cfg(test)] mod name {`), whose fixtures name
/// opcodes freely. A test module declared out of line (`mod tests;`) closes nothing: the code after
/// it is production code.
pub(super) fn production_code(source: &str) -> &str {
    let mut at = 0;
    while let Some(found) = source[at..].find("#[cfg(test)]\nmod ") {
        let start = at + found;
        let rest = &source[start + "#[cfg(test)]\nmod ".len()..];
        let name_end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        if rest[name_end..].starts_with(" {") {
            return &source[..start];
        }
        at = start + 1;
    }
    source
}
