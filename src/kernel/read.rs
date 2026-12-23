
use super::{Value, intern, list};

/// What a read form becomes: Values for the walker and qx, heap words for %sys-parse (sys.rs), from the one reader.
pub trait Build {
    type T;
    fn atom(&mut self, a: Atom) -> Result<Self::T, String>;
    fn list(&mut self, xs: Vec<Self::T>) -> Result<Self::T, String>;
    fn block(&mut self, label: Option<u32>, xs: Vec<Self::T>) -> Result<Self::T, String>;
    fn name<'a>(&'a self, x: &'a Self::T) -> Option<&'a str>;
}

pub enum Atom<'a> { Sym(&'a str), Bytes(Vec<u8>), Int(i64), Float(f64), Bool(bool), Nil, Ref(u32) }

struct Values;

impl Build for Values {
    type T = Value;
    fn atom(&mut self, a: Atom) -> Result<Value, String> {
        Ok(match a { Atom::Sym(s) => Value::Sym(intern(s)), Atom::Bytes(b) => Value::Bytes(std::rc::Rc::new(b)), Atom::Int(i) => Value::Int(i), Atom::Float(f) => Value::Float(f), Atom::Bool(b) => Value::Bool(b), Atom::Nil => Value::Nil, Atom::Ref(l) => Value::Ref(l) })
    }
    fn list(&mut self, xs: Vec<Value>) -> Result<Value, String> { Ok(list(xs)) }
    fn block(&mut self, label: Option<u32>, xs: Vec<Value>) -> Result<Value, String> { Ok(Value::Block(label, std::rc::Rc::new(xs))) }
    fn name<'a>(&'a self, x: &'a Value) -> Option<&'a str> { if let Value::Sym(s) = x { Some(s) } else { None } }
}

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
    fn under(self, head: Option<&str>) -> Mode {
        match (self, head) {
            (Mode::Code, Some("quote")) => Mode::Data,
            (Mode::Code, Some("quasiquote")) => Mode::Template,
            (Mode::Template, Some("unquote" | "unquote-splicing")) => Mode::Code,
            (m, _) => m,
        }
    }
}

struct Reader<'s, B> {
    src: &'s [u8],
    pos: usize,
    line: u32,
    mode: Mode,
    b: B,
}

pub fn read_all(src: &[u8]) -> Result<Vec<Value>, String> { read_with(src, Values) }

pub fn read_with<B: Build>(src: &[u8], b: B) -> Result<Vec<B::T>, String> {
    let mut r = Reader { src, pos: 0, line: 1, mode: Mode::Code, b };
    let mut forms = Vec::new();
    while r.skip_blank() {
        forms.push(r.form()?);
    }
    Ok(forms)
}

fn arity(head: Option<&str>, n: usize, line: u32) -> Result<(), String> {
    let Some(h) = head else { return Ok(()) };
    match ARITY.iter().find(|(name, ..)| *name == h) {
        Some(&(name, lo, hi)) if !(lo..=hi).contains(&n) => Err(format!("qc read: line {line}: malformed {name}: {} operands", n - 1)),
        _ => Ok(()),
    }
}

impl<B: Build> Reader<'_, B> {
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

    fn form(&mut self) -> Result<B::T, String> {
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
                let outer = self.mode;
                self.mode = outer.under(Some(head));
                let operand = self.form();
                self.mode = outer;
                let head = self.b.atom(Atom::Sym(head))?;
                self.b.list(vec![head, operand?])
            }
            Some(b'#') if self.src.get(self.pos + 1) == Some(&b'[') => self.block(None),
            Some(b'#') if self.src.get(self.pos + 1).is_some_and(u8::is_ascii_digit) => {
                let start = self.pos + 1;
                self.pos = start;
                while self.peek().is_some_and(|b| b.is_ascii_digit()) { self.pos += 1 }
                let label: u32 = std::str::from_utf8(&self.src[start..self.pos]).ok().and_then(|t| t.parse().ok()).ok_or_else(|| self.error("a bad label"))?;
                match self.peek() {
                    Some(b'#') => { self.pos += 1; self.b.atom(Atom::Ref(label)) }
                    Some(b'=') if self.src.get(self.pos + 1..self.pos + 3) == Some(b"#[") => { self.pos += 1; self.block(Some(label)) }
                    Some(b'=') => Err(self.error("a label names a block")),
                    _ => Err(self.error("a label ends with = or #")),
                }
            }
            Some(b'"') => {
                self.pos += 1;
                let s = match String::from_utf8(self.string()?) { Ok(t) => self.b.atom(Atom::Sym(&t))?, Err(e) => self.b.atom(Atom::Bytes(e.into_bytes()))? };
                if self.mode == Mode::Code { let q = self.b.atom(Atom::Sym("quote"))?; self.b.list(vec![q, s]) } else { Ok(s) }
            }
            _ => self.atom(),
        }
    }

    fn block(&mut self, label: Option<u32>) -> Result<B::T, String> {
        self.pos += 2;
        let mut items = Vec::new();
        loop {
            if !self.skip_blank() { return Err(self.error("unclosed '#['")) }
            if self.peek() == Some(b']') { self.pos += 1; break }
            items.push(self.form()?);
        }
        self.b.block(label, items)
    }

    fn list(&mut self) -> Result<B::T, String> {
        let (outer, line) = (self.mode, self.line);
        let mut items = Vec::new();
        let result = loop {
            if !self.skip_blank() {
                break Err(self.error("unclosed '('"));
            }
            if self.peek() == Some(b')') {
                self.pos += 1;
                if outer == Mode::Code && let Err(e) = arity(items.first().and_then(|h| self.b.name(h)), items.len(), line) { break Err(e) }
                break self.b.list(items);
            }
            match self.form() {
                Ok(item) => {
                    if items.is_empty() {
                        self.mode = outer.under(self.b.name(&item));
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

    fn atom(&mut self) -> Result<B::T, String> {
        let start = self.pos;
        while self.peek().is_some_and(|b| !b.is_ascii_whitespace() && !DELIMITERS.contains(&b)) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.error("atom is not UTF-8"))?;
        let a = match text {
            "nil" if self.mode != Mode::Code => Atom::Nil,
            "#t" => Atom::Bool(true),
            "#f" => Atom::Bool(false),
            _ => number(text).unwrap_or(Atom::Sym(text)),
        };
        self.b.atom(a)
    }
}

fn number(text: &str) -> Option<Atom<'_>> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let int = match digits.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok().map(|u| if negative { (u as i64).wrapping_neg() } else { u as i64 }),
        None => text.parse::<i64>().ok(),
    };
    match (int, text.parse::<f64>()) {
        (Some(i), _) => Some(Atom::Int(i)),
        (None, Ok(f)) => Some(Atom::Float(f)),
        (None, Err(_)) => None,
    }
}
