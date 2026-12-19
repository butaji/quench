//! The QuenchCode reader: source bytes to s-expression `Tree`s. Startup-critical, so Rust.
//!
//! Atoms: integers (`-12`, `0x1F`), floats (`1.5`, `2e3`), strings with escapes, symbols, `#t`,
//! `#f` and `nil`. `'x` reads as `(quote x)`, `` `x `` as `(quasiquote x)`, `,x` as `(unquote x)`
//! and `,@x` as `(unquote-splicing x)`; `;` starts a comment to the end of the line.

use crate::tree::Tree;

/// Bytes that end an atom.
const DELIMITERS: &[u8] = b"()';\"`,";
/// The prefixes that wrap the next form, longest first: their text and the form's head.
const PREFIXES: &[(&[u8], &str)] = &[(b"'", "quote"), (b"`", "quasiquote"), (b",@", "unquote-splicing"), (b",", "unquote")];
const HEX_PREFIX: &[u8] = b"0x";

pub struct Reader<'s> {
    src: &'s [u8],
    pos: usize,
    line: u32,
}

/// Reads every top-level form of `src`.
pub fn read_all(src: &[u8]) -> Result<Vec<Tree>, String> {
    let mut r = Reader { src, pos: 0, line: 1 };
    let mut forms = Vec::new();
    while r.skip_blank() {
        forms.push(r.form()?);
    }
    Ok(forms)
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn error(&self, what: &str) -> String {
        format!("qc read: line {}: {what}", self.line)
    }

    /// Skips whitespace and comments; whether a byte remains.
    fn skip_blank(&mut self) -> bool {
        while let Some(b) = self.peek() {
            match b {
                b'\n' => self.line += 1,
                b';' => {
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.pos += 1;
                    }
                    continue;
                }
                b if b.is_ascii_whitespace() => {}
                _ => return true,
            }
            self.pos += 1;
        }
        false
    }

    fn form(&mut self) -> Result<Tree, String> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                self.list()
            }
            Some(b')') => Err(self.error("unexpected ')'")),
            Some(b'\'' | b'`' | b',') => {
                let rest = &self.src[self.pos..];
                let &(text, head) = PREFIXES.iter().find(|(p, _)| rest.starts_with(p)).ok_or_else(|| self.error("unknown prefix"))?;
                self.pos += text.len();
                if !self.skip_blank() {
                    return Err(self.error("nothing after a quote prefix"));
                }
                Ok(Tree::List(vec![Tree::Sym(head.into()), self.form()?]))
            }
            Some(b'"') => {
                self.pos += 1;
                self.string()
            }
            _ => self.atom(),
        }
    }

    fn list(&mut self) -> Result<Tree, String> {
        let mut items = Vec::new();
        loop {
            if !self.skip_blank() {
                return Err(self.error("unclosed '('"));
            }
            if self.peek() == Some(b')') {
                self.pos += 1;
                return Ok(Tree::List(items));
            }
            items.push(self.form()?);
        }
    }

    fn string(&mut self) -> Result<Tree, String> {
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or_else(|| self.error("unclosed string"))?;
            self.pos += 1;
            match b {
                b'"' => return Ok(Tree::Str(out)),
                b'\\' => out.push(self.escape()?),
                b'\n' => {
                    self.line += 1;
                    out.push(b);
                }
                _ => out.push(b),
            }
        }
    }

    fn escape(&mut self) -> Result<u8, String> {
        let b = self.peek().ok_or_else(|| self.error("unclosed string"))?;
        self.pos += 1;
        Ok(match b {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'0' => 0,
            b'\\' | b'"' => b,
            b'x' => {
                let hex = self.src.get(self.pos..self.pos + 2).ok_or_else(|| self.error("short \\x escape"))?;
                self.pos += 2;
                std::str::from_utf8(hex).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or_else(|| self.error("bad \\x escape"))?
            }
            _ => return Err(self.error("unknown escape")),
        })
    }

    fn atom(&mut self) -> Result<Tree, String> {
        let start = self.pos;
        while self.peek().is_some_and(|b| !b.is_ascii_whitespace() && !DELIMITERS.contains(&b)) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.error("atom is not UTF-8"))?;
        Ok(atom(text))
    }
}

/// The atom `text` spells: a constant, a number, or else a symbol.
pub(crate) fn atom(text: &str) -> Tree {
    match text {
        "#t" => return Tree::Bool(true),
        "#f" => return Tree::Bool(false),
        "nil" => return Tree::Nil,
        _ => {}
    }
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return Tree::Sym(text.into());
    }
    let int = match digits.strip_prefix(std::str::from_utf8(HEX_PREFIX).unwrap_or_default()) {
        Some(hex) => u64::from_str_radix(hex, 16).ok().map(|u| u as i64),
        None => digits.parse::<i64>().ok(),
    };
    match (int, text.parse::<f64>()) {
        (Some(i), _) => Tree::Int(if negative { i.wrapping_neg() } else { i }),
        (None, Ok(f)) => Tree::Float(f),
        (None, Err(_)) => Tree::Sym(text.into()),
    }
}

/// Writes `t` so that `read_all` reads it back as `t`.
pub fn write(t: &Tree, out: &mut String) {
    match t {
        Tree::List(items) => {
            out.push('(');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                write(item, out);
            }
            out.push(')');
        }
        Tree::Sym(s) => out.push_str(s),
        Tree::Str(bytes) => write_string(bytes, out),
        Tree::Int(i) => out.push_str(&i.to_string()),
        Tree::Float(f) => out.push_str(&format!("{f:?}")),
        Tree::Bool(b) => out.push_str(if *b { "#t" } else { "#f" }),
        Tree::Nil => out.push_str("nil"),
        Tree::Node(tag, _, kids) => write(&Tree::List(std::iter::once(Tree::Sym((*tag).into())).chain(kids.iter().cloned()).collect()), out),
    }
}

fn write_string(bytes: &[u8], out: &mut String) {
    out.push('"');
    for &b in bytes {
        match b {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            b'\n' => out.push_str("\\n"),
            b' '..=b'~' => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(s: &str) -> Tree {
        Tree::Sym(s.into())
    }

    #[test]
    fn atoms_and_lists() {
        let forms = read_all(b"(define x -12) 1.5 0x1F 2e3 \"a\\n\\\"b\\x41\" #t #f nil 'y ; note\n-").unwrap();
        assert_eq!(forms, vec![
            Tree::List(vec![sym("define"), sym("x"), Tree::Int(-12)]),
            Tree::Float(1.5),
            Tree::Int(31),
            Tree::Float(2000.0),
            Tree::Str(b"a\n\"bA".to_vec()),
            Tree::Bool(true),
            Tree::Bool(false),
            Tree::Nil,
            Tree::List(vec![sym("quote"), sym("y")]),
            sym("-"),
        ]);
    }

    #[test]
    fn round_trips() {
        let src = "(fn (a b) (if (<= a 1) \"x\\\\y\\x01\" (+ a -2.5)) '(1 (2 nil) #t) (.. a b) (put! t \"k\" 9223372036854775807))";
        let forms = read_all(src.as_bytes()).unwrap();
        let mut out = String::new();
        write(&forms[0], &mut out);
        assert_eq!(read_all(out.as_bytes()).unwrap(), forms);
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(read_all(b"(a\n(b").unwrap_err(), "qc read: line 2: unclosed '('");
        assert!(read_all(b")").is_err());
        assert!(read_all(b"\"\\q\"").is_err());
    }
}
