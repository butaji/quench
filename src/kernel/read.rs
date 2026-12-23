
use super::mem::{self, K_BLOCK, K_INT64, K_PAIR, Mem, W};

/// The one reader places what it reads as words of M: in its static region (code and data that live as long as M), or in its
/// heap (%sys-parse, kept values). Names are placed once each, so two equal names are one word.
pub struct Words<'m> { pub m: &'m Mem, pub heap: bool, names: std::collections::HashMap<Vec<u8>, W>, labels: std::collections::HashMap<u32, W> }

pub enum Atom<'a> { Sym(&'a str), Bytes(Vec<u8>), Int(i64), Float(f64), Bool(bool), Nil, Ref(u32) }

impl Words<'_> {
    fn cell(&self, kind: u64, size: usize) -> Result<W, String> {
        if self.heap { self.m.alloc(kind, size).map_err(|_| "qc read: the form outgrew its reserve".to_string()) } else { Ok(self.m.alloc_static(kind, size)) }
    }
    fn name_word(&mut self, b: &[u8]) -> Result<W, String> {
        if !self.heap { return Ok(self.m.static_str(b)) }
        if let Some(&w) = self.names.get(b) { return Ok(w) }
        let w = self.m.alloc_str(b).map_err(|_| "qc read: the form outgrew its reserve".to_string())?;
        self.names.insert(b.to_vec(), w);
        Ok(w)
    }
    fn atom(&mut self, a: Atom) -> Result<W, String> {
        Ok(match a {
            Atom::Sym(s) => self.name_word(s.as_bytes())?,
            Atom::Bytes(b) => self.name_word(&b)?,
            Atom::Int(i) => match W::small(i) { Some(w) => w, None => { let w = self.cell(K_INT64, 1)?; mem::set(w, 1, W(i as u64)); w } },
            Atom::Float(f) => W::float(f),
            Atom::Bool(b) => if b { W::TRUE } else { W::FALSE },
            Atom::Nil => W::NIL,
            Atom::Ref(l) => self.labels.get(&l).copied().ok_or_else(|| format!("qc read: #{l}# before its block ends"))?,
        })
    }
    fn list(&mut self, xs: Vec<W>) -> Result<W, String> {
        xs.into_iter().rev().try_fold(W::NIL, |d, a| { let w = self.cell(K_PAIR, 2)?; mem::set(w, mem::PAIR_CAR, a); mem::set(w, mem::PAIR_CDR, d); Ok(w) })
    }
    fn block(&mut self, label: Option<u32>, xs: Vec<W>) -> Result<W, String> {
        let w = self.cell(K_BLOCK, xs.len())?;
        for (i, x) in xs.into_iter().enumerate() { mem::set(w, i + 1, x) }
        if let Some(l) = label { self.labels.insert(l, w); }
        Ok(w)
    }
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

struct Reader<'s, 'm> {
    src: &'s [u8],
    pos: usize,
    line: u32,
    mode: Mode,
    b: Words<'m>,
}

/// Reads SRC as code (a string is (quote "s"), nil a name) or, with DATA, as data.
pub fn read_into(m: &Mem, heap: bool, data: bool, src: &[u8]) -> Result<Vec<W>, String> {
    let b = Words { m, heap, names: Default::default(), labels: Default::default() };
    let mut r = Reader { src, pos: 0, line: 1, mode: if data { Mode::Data } else { Mode::Code }, b };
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

impl Reader<'_, '_> {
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

    fn form(&mut self) -> Result<W, String> {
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

    fn block(&mut self, label: Option<u32>) -> Result<W, String> {
        self.pos += 2;
        let mut items = Vec::new();
        loop {
            if !self.skip_blank() { return Err(self.error("unclosed '#['")) }
            if self.peek() == Some(b']') { self.pos += 1; break }
            items.push(self.form()?);
        }
        self.b.block(label, items)
    }

    fn list(&mut self) -> Result<W, String> {
        let (outer, line) = (self.mode, self.line);
        let mut items = Vec::new();
        let result = loop {
            if !self.skip_blank() {
                break Err(self.error("unclosed '('"));
            }
            if self.peek() == Some(b')') {
                self.pos += 1;
                if outer == Mode::Code && let Err(e) = arity(items.first().and_then(|h| super::name(*h)), items.len(), line) { break Err(e) }
                break self.b.list(items);
            }
            match self.form() {
                Ok(item) => {
                    if items.is_empty() {
                        self.mode = outer.under(super::name(item));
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

    fn atom(&mut self) -> Result<W, String> {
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
