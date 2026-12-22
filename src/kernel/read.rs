
use std::rc::Rc;

use super::{Value, intern};

const DELIMITERS: &[u8] = b"()';\"`,";

const PREFIXES: &[(&str, &str)] = &[("'", "quote"), ("`", "quasiquote"), (",@", "unquote-splicing"), (",", "unquote")];

const ARITY: &[(&str, usize, usize)] =
    &[("if", 3, 4), ("quote", 2, 2), ("fn", 3, usize::MAX), ("let", 3, usize::MAX), ("reset", 2, usize::MAX), ("shift", 3, usize::MAX)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    Data,
    Template,
}

impl Mode {
    fn under(self, head: &Value) -> Mode {
        let Value::Sym(h) = head else { return self };
        match (self, h.as_str()) {
            (Mode::Code, "quote") => Mode::Data,
            (Mode::Code, "quasiquote") => Mode::Template,
            (Mode::Template, "unquote" | "unquote-splicing") => Mode::Code,
            (m, _) => m,
        }
    }
}

struct Reader<'s> {
    src: &'s [u8],
    pos: usize,
    line: u32,
    mode: Mode,
}

pub fn read_all(src: &[u8]) -> Result<Vec<Value>, String> {
    let mut r = Reader { src, pos: 0, line: 1, mode: Mode::Code };
    let mut forms = Vec::new();
    while r.skip_blank() {
        forms.push(r.form()?);
    }
    Ok(forms)
}

fn list(items: Vec<Value>) -> Value {
    items.into_iter().rev().fold(Value::Nil, |tail, x| Value::Pair(Rc::new((x, tail))))
}

fn arity(items: &[Value], line: u32) -> Result<(), String> {
    let Some(Value::Sym(h)) = items.first() else { return Ok(()) };
    match ARITY.iter().find(|(name, ..)| *name == h.as_str()) {
        Some(&(name, lo, hi)) if !(lo..=hi).contains(&items.len()) => {
            Err(format!("qc read: line {line}: malformed {name}: {} operands", items.len() - 1))
        }
        _ => Ok(()),
    }
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn error(&self, what: &str) -> String {
        format!("qc read: line {}: {what}", self.line)
    }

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

    fn form(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                self.list()
            }
            Some(b')') => Err(self.error("unexpected ')'")),
            Some(b'\'' | b'`' | b',') => {
                let rest = &self.src[self.pos..];
                let &(text, head) = PREFIXES.iter().find(|(p, _)| rest.starts_with(p.as_bytes())).ok_or_else(|| self.error("unknown prefix"))?;
                self.pos += text.len();
                if !self.skip_blank() {
                    return Err(self.error("nothing after a quote prefix"));
                }
                let head = Value::Sym(intern(head));
                let outer = self.mode;
                self.mode = outer.under(&head);
                let operand = self.form();
                self.mode = outer;
                Ok(list(vec![head, operand?]))
            }
            Some(b'"') => {
                self.pos += 1;
                let s = Value::Sym(intern(&String::from_utf8_lossy(&self.string()?)));
                Ok(if self.mode == Mode::Code { list(vec![Value::Sym(intern("quote")), s]) } else { s })
            }
            _ => self.atom(),
        }
    }

    fn list(&mut self) -> Result<Value, String> {
        let (outer, line) = (self.mode, self.line);
        let mut items = Vec::new();
        let result = loop {
            if !self.skip_blank() {
                break Err(self.error("unclosed '('"));
            }
            if self.peek() == Some(b')') {
                self.pos += 1;
                break if outer == Mode::Code { arity(&items, line).map(|()| list(items)) } else { Ok(list(items)) };
            }
            match self.form() {
                Ok(item) => {
                    if items.is_empty() {
                        self.mode = outer.under(&item);
                    }
                    items.push(item);
                }
                Err(e) => break Err(e),
            }
        };
        self.mode = outer;
        result
    }

    fn string(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or_else(|| self.error("unclosed string"))?;
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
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

    fn atom(&mut self) -> Result<Value, String> {
        let start = self.pos;
        while self.peek().is_some_and(|b| !b.is_ascii_whitespace() && !DELIMITERS.contains(&b)) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.error("atom is not UTF-8"))?;
        Ok(match text {
            "nil" if self.mode != Mode::Code => Value::Nil,
            _ => number(text).unwrap_or_else(|| Value::Sym(intern(text))),
        })
    }
}

fn number(text: &str) -> Option<Value> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let int = match digits.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok().map(|u| if negative { (u as i64).wrapping_neg() } else { u as i64 }),
        None => text.parse::<i64>().ok(),
    };
    match (int, text.parse::<f64>()) {
        (Some(i), _) => Some(Value::Int(i)),
        (None, Ok(f)) => Some(Value::Float(f)),
        (None, Err(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(src: &str) -> String {
        read_all(src.as_bytes()).unwrap().iter().map(super::super::show).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn atoms_and_lists() {
        assert_eq!(text("(define x -12) 1.5 0x1F 2e3 \"a b\" #t #f nil 'y ; note\n-"), "(define x -12) 1.5 31 2000.0 (quote a b) #t #f nil (quote y) -");
    }

    #[test]
    fn quoted_data_reads_as_written() {
        assert_eq!(text("'(1 \"s\" nil) (quote (nil \"t\")) (f nil \"u\")"), "(quote (1 s ())) (quote (() t)) (f nil (quote u))");
        assert_eq!(text("`(a \"b\" ,(f \"c\") nil)"), "(quasiquote (a b (unquote (f (quote c))) ()))");
    }

    #[test]
    fn escapes() {
        assert_eq!(text("'\"a\\n\\\"b\\x41\""), "(quote a\n\"bA)");
    }

    #[test]
    fn errors_name_the_line() {
        assert_eq!(read_all(b"(a\n(b").err().unwrap(), "qc read: line 2: unclosed '('");
        assert!(read_all(b")").is_err());
        assert_eq!(read_all(b"(f\n (if a b c d))").err().unwrap(), "qc read: line 2: malformed if: 4 operands");
        assert!(read_all(b"(quote (if) (fn))").is_err() && read_all(b"'(if (fn) (let))").is_ok());
        assert!(read_all(b"\"\\q\"").is_err());
    }
}
