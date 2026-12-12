use std::iter::Peekable;
use std::str::Chars;

include!("js_runtime_esm_imports/imports.rs");

/// The lexical state of the import scan: code, or a comment or string literal it copies whole.
#[derive(Clone, Copy, PartialEq)]
enum Lexical {
    Code,
    LineComment,
    BlockComment,
    Str(char),
}

/// Replaces each `import` statement the scan can lower, with its `require` form.
struct Scanner<'s> {
    source: &'s str,
    chars: Peekable<Chars<'s>>,
    out: String,
    state: Lexical,
    prev: Option<char>,
}

impl Scanner<'_> {
    fn step(&mut self, ch: char) {
        match self.state {
            Lexical::Code => self.code(ch),
            _ => self.literal(ch),
        }
    }

    fn code(&mut self, ch: char) {
        match ch {
            '/' if self.chars.peek() == Some(&'/') => {
                self.chars.next();
                self.open("//", Lexical::LineComment, '/');
            }
            '/' if self.chars.peek() == Some(&'*') => {
                self.chars.next();
                self.open("/*", Lexical::BlockComment, '*');
            }
            '"' | '\'' | '`' => {
                self.state = Lexical::Str(ch);
                self.emit(ch);
            }
            'i' if self.chars.peek() == Some(&'m') => self.import(ch),
            _ => self.emit(ch),
        }
    }

    /// Copies a comment or string literal character, leaving it at its closing character.
    fn literal(&mut self, ch: char) {
        self.state = literal_step(self.state, ch, self.prev);
        self.emit(ch);
    }

    /// The `import` whose `i` was just read: lowered when it is an import clause the scan
    /// converts, and copied otherwise.
    fn import(&mut self, ch: char) {
        let after: String = self.chars.clone().collect();
        if !import_clause_starts(&after) {
            return self.emit(ch);
        }
        let Some((replacement, rest)) = convert_import_statement(&after) else {
            return self.emit(ch);
        };
        let consumed = self.source.len() - rest.len();
        self.out.push_str(&replacement);
        self.chars = self.source[consumed..].chars().peekable();
        self.prev = Some(ch);
    }

    /// Copies a plain character.
    fn emit(&mut self, ch: char) {
        self.out.push(ch);
        self.prev = Some(ch);
    }

    /// Copies the opener `text` of a comment and enters `state`, where `prev` is its last char.
    fn open(&mut self, text: &str, state: Lexical, prev: char) {
        self.out.push_str(text);
        self.state = state;
        self.prev = Some(prev);
    }
}

/// The state after `ch` in a comment or string: a line comment ends at its newline, a block
/// comment at `*/`, and a string at its quote unless the quote is escaped.
fn literal_step(state: Lexical, ch: char, prev: Option<char>) -> Lexical {
    match state {
        Lexical::LineComment if ch == '\n' => Lexical::Code,
        Lexical::BlockComment if prev == Some('*') && ch == '/' => Lexical::Code,
        Lexical::Str(quote) if ch == quote && prev != Some('\\') => Lexical::Code,
        _ => state,
    }
}

pub fn transform_esm_imports(source: &str) -> String {
    let source = transform_import_meta(source);
    let mut scanner = Scanner {
        source: &source,
        chars: source.chars().peekable(),
        out: String::with_capacity(source.len()),
        state: Lexical::Code,
        prev: None,
    };
    while let Some(ch) = scanner.chars.next() {
        scanner.step(ch);
    }
    scanner.out
}

/// Bytes reserved beyond the source for the `exports.` assignments that replace export
/// declarations.
const EXPORT_REWRITE_SLACK: usize = 64;

/// Whether `after` (the text past an `i`) is `mport` followed by whitespace or a `{`.
fn import_clause_starts(after: &str) -> bool {
    after.starts_with("mport")
        && matches!(
            skip_chars(after, 5).chars().next(),
            Some(first) if first.is_whitespace() || first == '{'
        )
}

/// Lower the small, host-facing ESM surface needed by CommonJS
/// `require()` under `--experimental-require-module`. OXC/runtime owns the
/// JavaScript syntax; this pass only materializes the namespace assignments
/// that are otherwise mechanical consequences of export declarations.
pub fn transform_esm_module(source: &str) -> String {
    let source = transform_esm_imports(source);
    let mut out = String::with_capacity(source.len() + EXPORT_REWRITE_SLACK);
    for line in source.lines() {
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        if let Some(rest) = trimmed.strip_prefix("export default ") {
            out.push_str(indent);
            out.push_str("exports.default = ");
            out.push_str(rest);
            out.push('\n');
        } else if let Some(declaration) = trimmed.strip_prefix("export ").filter(|rest| {
            rest.starts_with("const ") || rest.starts_with("let ") || rest.starts_with("var ")
        }) {
            push_declaration_export(&mut out, indent, declaration);
        } else if let Some(rest) = trimmed.strip_prefix("export {") {
            push_export_list(&mut out, indent, rest);
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A variable declaration, then the `exports` assignment of each name it declares.
fn push_declaration_export(out: &mut String, indent: &str, declaration: &str) {
    out.push_str(indent);
    out.push_str(declaration);
    out.push('\n');
    for name in declared_names(declaration) {
        push_export_assignment(out, indent, name, name);
    }
}

/// The names a `const`, `let` or `var` declaration binds, before their initializers.
fn declared_names(declaration: &str) -> impl Iterator<Item = &str> {
    declaration
        .split_once('=')
        .map(|(left, _)| left.trim())
        .unwrap_or_default()
        .trim_start_matches("const ")
        .trim_start_matches("let ")
        .trim_start_matches("var ")
        .split(',')
        .filter_map(|name| name.split_whitespace().next())
        .filter(|name| !name.is_empty())
}

/// An `export { local as exported, ... }` list, as `exports` assignments.
fn push_export_list(out: &mut String, indent: &str, rest: &str) {
    out.push_str(indent);
    out.push_str("// export list lowered by quench\n");
    let names = rest.split('}').next().unwrap_or_default();
    for entry in names.split(',') {
        let mut parts = entry.trim().split(" as ");
        let local = parts.next().unwrap_or_default().trim();
        let exported = parts.next().unwrap_or(local).trim();
        if !local.is_empty() {
            push_export_assignment(out, indent, exported, local);
        }
    }
}

fn push_export_assignment(out: &mut String, indent: &str, exported: &str, local: &str) {
    out.push_str(indent);
    out.push_str("exports.");
    out.push_str(exported);
    out.push_str(" = ");
    out.push_str(local);
    out.push_str(";\n");
}

fn skip_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((idx, _)) => &s[idx..],
        None => s,
    }
}

/// Replace `import.meta` with a `globalThis.import_meta` reference.
///
/// The runtime has no native `import.meta` object; the host preloads one on
/// the global. This keeps the syntax intact for subsequent reducer passes.
fn transform_import_meta(source: &str) -> String {
    source
        .replace("import.meta.url", "globalThis.import_meta.url")
        .replace("import.meta.dirname", "globalThis.import_meta.dirname")
        .replace("import.meta.filename", "globalThis.import_meta.filename")
}
