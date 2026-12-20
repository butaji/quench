//! The QuenchCode reader: source bytes to s-expression Blocks. Startup-critical, so Rust.
//!
//! Atoms: integers (`-12`, `0x1F`), floats (`1.5`, `2e3`), strings with escapes, symbols, `#t`,
//! `#f` and `nil`. `'x` reads as `(quote x)`, `` `x `` as `(quasiquote x)`, `,x` as `(unquote x)`
//! and `,@x` as `(unquote-splicing x)`; `;` starts a comment to the end of the line.
//!
//! Source reads as compiler input: a string literal reads as `(quote "s")` and `nil` as the symbol
//! `nil`, so symbols are the only bare strings a compiler sees and no list has a hole. Quoted data
//! (`(quote x)`, `'x`) reads as written: strings are strings and `nil` is nil. A quasiquote's
//! template reads as data too, its `unquote`s and `unquote-splicing`s as code again.

use crate::block::{Blocks, Head, Ref};

/// Bytes that end an atom.
const DELIMITERS: &[u8] = b"()';\"`,";

pub(crate) fn is_atom_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !DELIMITERS.contains(&b)
}
/// The prefixes that wrap the next form, longest first: their text and the form's head.
const PREFIXES: &[(&[u8], Head)] = &[(b"'", Head::Quote), (b"`", Head::Quasiquote), (b",@", Head::UnquoteSplicing), (b",", Head::Unquote)];

/// How the form being read reads: as code, as quoted data, or as a quasiquote's template (data
/// whose unquotes are code).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    Data,
    Template,
}

impl Mode {
    /// The mode of the operand of a form headed by `head`.
    fn under(self, head: Ref) -> Mode {
        match self {
            Mode::Code if head == Ref::head(Head::Quote) => Mode::Data,
            Mode::Code if head == Ref::head(Head::Quasiquote) => Mode::Template,
            Mode::Template if head == Ref::head(Head::Unquote) || head == Ref::head(Head::UnquoteSplicing) => Mode::Code,
            m => m,
        }
    }
}
const HEX_PREFIX: &[u8] = b"0x";

pub struct Reader<'s, 'b> {
    src: &'s [u8],
    pos: usize,
    line: u32,
    b: &'b mut Blocks,
    mode: Mode,
}

/// Reads every top-level form of `src` into `b`: the list of the forms.
pub fn read_all(b: &mut Blocks, src: &[u8]) -> Result<Ref, String> {
    read(b, src, Mode::Code)
}

/// Reads `src`, the text of quoted data (as `Blocks::write` writes it), into `b`: the list of its
/// forms.
pub fn read_data(b: &mut Blocks, src: &[u8]) -> Result<Ref, String> {
    read(b, src, Mode::Data)
}

fn read(b: &mut Blocks, src: &[u8], mode: Mode) -> Result<Ref, String> {
    let base = b.base();
    let mut r = Reader { src, pos: 0, line: 1, b, mode };
    while r.skip_blank() {
        let f = r.form()?;
        r.b.push(f);
    }
    Ok(r.b.close(base))
}

impl Reader<'_, '_> {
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

    fn form(&mut self) -> Result<Ref, String> {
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
                let head = Ref::head(head);
                let outer = self.mode;
                self.mode = outer.under(head);
                let operand = self.form();
                self.mode = outer;
                Ok(self.b.node_of(&[head, operand?]))
            }
            Some(b'"') => {
                self.pos += 1;
                let s = self.string()?;
                Ok(if self.mode == Mode::Code { self.b.node_of(&[Ref::head(Head::Quote), s]) } else { s })
            }
            _ => self.atom(),
        }
    }

    fn list(&mut self) -> Result<Ref, String> {
        let base = self.b.base();
        let outer = self.mode;
        loop {
            if !self.skip_blank() {
                self.mode = outer;
                return Err(self.error("unclosed '('"));
            }
            if self.peek() == Some(b')') {
                self.pos += 1;
                self.mode = outer;
                return Ok(self.b.close(base));
            }
            let item = self.form()?;
            if self.b.base() == base {
                self.mode = outer.under(item);
            }
            self.b.push(item);
        }
    }

    fn string(&mut self) -> Result<Ref, String> {
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or_else(|| self.error("unclosed string"))?;
            self.pos += 1;
            match b {
                b'"' => break,
                b'\\' => out.push(self.escape()?),
                b'\n' => {
                    self.line += 1;
                    out.push(b);
                }
                _ => out.push(b),
            }
        }
        Ok(self.b.string(&out))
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

    fn atom(&mut self) -> Result<Ref, String> {
        let start = self.pos;
        while self.peek().is_some_and(is_atom_byte) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.error("atom is not UTF-8"))?;
        Ok(match text {
            "#t" => Ref::TRUE,
            "#f" => Ref::FALSE,
            _ if self.mode != Mode::Code && text == Head::Nil.text() => Ref::NIL,
            _ => number(self.b, text).unwrap_or_else(|| self.b.symbol(text.as_bytes())),
        })
    }
}

/// The number `text` spells, if it spells one.
fn number(b: &mut Blocks, text: &str) -> Option<Ref> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let int = match digits.strip_prefix(std::str::from_utf8(HEX_PREFIX).unwrap_or_default()) {
        Some(hex) => u64::from_str_radix(hex, 16).ok().map(|u| if negative { (u as i64).wrapping_neg() } else { u as i64 }),
        // Signed, so the least integer reads as one.
        None => text.parse::<i64>().ok(),
    };
    match (int, text.parse::<f64>()) {
        (Some(i), _) => Some(b.int(i)),
        (None, Ok(f)) => Some(b.float(f)),
        (None, Err(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(src: &str) -> String {
        let mut b = Blocks::default();
        let forms = read_all(&mut b, src.as_bytes()).unwrap();
        let mut out = String::new();
        b.write(forms, 0, &mut out);
        out
    }

    #[test]
    fn atoms_and_lists() {
        assert_eq!(
            text("(define x -12) 1.5 0x1F 2e3 \"a\\n\\\"b\\x41\" #t #f nil 'y ; note\n-"),
            "((define x -12) 1.5 31 2000.0 \"a\\n\\\"bA\" #t #f nil (quote y) -)"
        );
    }

    #[test]
    fn quoted_data_reads_as_written() {
        assert_eq!(text("'(1 \"s\" nil) (quote (nil \"t\")) (f nil \"u\")"), "((quote (1 \"s\" nil)) (quote (nil \"t\")) (f nil \"u\"))");
        let mut b = Blocks::default();
        let forms = read_all(&mut b, b"'(nil) nil").unwrap();
        let quoted = b.kids(b.items(forms.payload())[0].payload())[0];
        assert_eq!(b.items(quoted.payload()), &[Ref::NIL]);
        assert_eq!(b.atom(b.items(forms.payload())[1]), crate::block::Atom::Sym(b"nil"));
    }

    #[test]
    fn round_trips() {
        let src = "(fn (a b) (if (<= a 1) \"x\\\\y\\x01\" (+ a -2.5)) '(1 (2 nil) #t) (.. a b) (put! t \"k\" 9223372036854775807))";
        let once = text(src);
        assert_eq!(text(&once[1..once.len() - 1]), once);
    }

    #[test]
    fn errors_name_the_line() {
        let mut b = Blocks::default();
        assert_eq!(read_all(&mut b, b"(a\n(b").unwrap_err(), "qc read: line 2: unclosed '('");
        assert!(read_all(&mut b, b")").is_err());
        assert!(read_all(&mut b, b"\"\\q\"").is_err());
    }
}
