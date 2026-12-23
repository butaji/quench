use std::collections::HashMap;

use super::mem::{self, K_BLOCK, K_INT64, K_PAIR, Mem, W};

const DELIMITERS: &[u8] = b"()';\"`,";

const PREFIXES: &[(&str, &str)] = &[("'", "quote"), ("`", "quasiquote"), (",@", "unquote-splicing"), (",", "unquote")];

const ARITY: &[(&str, usize, usize)] =
    &[("if", 3, 4), ("quote", 2, 2), ("fn", 3, usize::MAX), ("let", 3, usize::MAX), ("reset", 2, usize::MAX), ("shift", 3, usize::MAX)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Code, Data, Template }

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

/// The one reader places what it reads as words of M: in its static region (code and data that live as long as M), or in its
/// heap (%sys-parse, kept values). Names are placed once each, so two equal names are one word.
struct Reader<'s, 'm> { src: &'s [u8], pos: usize, line: u32, mode: Mode, m: &'m Mem, heap: bool, names: HashMap<Vec<u8>, W>, labels: HashMap<u32, W> }

/// Reads SRC as code (a string is (quote "s"), nil a name) or, with DATA, as data.
pub fn read_into(m: &Mem, heap: bool, data: bool, src: &[u8]) -> Result<Vec<W>, String> {
    let mut r = Reader { src, pos: 0, line: 1, mode: if data { Mode::Data } else { Mode::Code }, m, heap, names: HashMap::new(), labels: HashMap::new() };
    let mut forms = Vec::new();
    while r.skip_blank() { forms.push(r.form()?) }
    Ok(forms)
}

fn arity(head: Option<&str>, n: usize, line: u32) -> Result<(), String> {
    match ARITY.iter().find(|(name, ..)| Some(*name) == head) {
        Some(&(name, lo, hi)) if !(lo..=hi).contains(&n) => Err(format!("qc read: line {line}: malformed {name}: {} operands", n - 1)),
        _ => Ok(()),
    }
}

impl Reader<'_, '_> {
    fn cell(&self, kind: u64, size: usize) -> Result<W, String> {
        if self.heap { self.m.alloc(kind, size).map_err(|_| "qc read: the form outgrew its reserve".to_string()) } else { Ok(self.m.alloc_static(kind, size)) }
    }

    fn name(&mut self, b: &[u8]) -> Result<W, String> {
        if !self.heap { return Ok(self.m.static_str(b)) }
        if let Some(&w) = self.names.get(b) { return Ok(w) }
        let w = self.m.alloc_str(b).map_err(|_| "qc read: the form outgrew its reserve".to_string())?;
        self.names.insert(b.to_vec(), w);
        Ok(w)
    }

    fn list_of(&mut self, xs: Vec<W>, tail: W) -> Result<W, String> {
        xs.into_iter().rev().try_fold(tail, |d, a| { let w = self.cell(K_PAIR, 2)?; mem::set(w, mem::PAIR_CAR, a); mem::set(w, mem::PAIR_CDR, d); Ok(w) })
    }

    fn peek(&self) -> Option<u8> { self.src.get(self.pos).copied() }

    fn error(&self, what: &str) -> String { format!("qc read: line {}: {what}", self.line) }

    fn skip_blank(&mut self) -> bool {
        while let Some(b) = self.peek() {
            match b {
                b'\n' => self.line += 1,
                b';' => { while self.peek().is_some_and(|b| b != b'\n') { self.pos += 1 } continue }
                b if b.is_ascii_whitespace() => {}
                _ => return true,
            }
            self.pos += 1;
        }
        false
    }

    fn form(&mut self) -> Result<W, String> {
        match self.peek() {
            Some(b'(') => { self.pos += 1; self.list() }
            Some(b')') => Err(self.error("unexpected ')'")),
            Some(b'\'' | b'`' | b',') => {
                let rest = &self.src[self.pos..];
                let &(text, head) = PREFIXES.iter().find(|(p, _)| rest.starts_with(p.as_bytes())).ok_or_else(|| self.error("unknown prefix"))?;
                self.pos += text.len();
                if !self.skip_blank() { return Err(self.error("nothing after a quote prefix")) }
                let outer = self.mode;
                self.mode = outer.under(Some(head));
                let operand = self.form();
                self.mode = outer;
                let head = self.name(head.as_bytes())?;
                self.list_of(vec![head, operand?], W::NIL)
            }
            Some(b'#') if self.src.get(self.pos + 1) == Some(&b'[') => self.block(None),
            Some(b'#') if self.src.get(self.pos + 1).is_some_and(u8::is_ascii_digit) => {
                let start = self.pos + 1;
                self.pos = start;
                while self.peek().is_some_and(|b| b.is_ascii_digit()) { self.pos += 1 }
                let label: u32 = std::str::from_utf8(&self.src[start..self.pos]).ok().and_then(|t| t.parse().ok()).ok_or_else(|| self.error("a bad label"))?;
                match self.peek() {
                    Some(b'#') => { self.pos += 1; self.labels.get(&label).copied().ok_or_else(|| format!("qc read: #{label}# before its block ends")) }
                    Some(b'=') if self.src.get(self.pos + 1..self.pos + 3) == Some(b"#[") => { self.pos += 1; self.block(Some(label)) }
                    Some(b'=') => Err(self.error("a label names a block")),
                    _ => Err(self.error("a label ends with = or #")),
                }
            }
            Some(b'"') => {
                self.pos += 1;
                let s = self.string()?;
                let s = self.name(&s)?;
                if self.mode == Mode::Code { let q = self.name(b"quote")?; self.list_of(vec![q, s], W::NIL) } else { Ok(s) }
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
        let w = self.cell(K_BLOCK, items.len())?;
        for (i, x) in items.into_iter().enumerate() { mem::set(w, i + 1, x) }
        if let Some(l) = label { self.labels.insert(l, w); }
        Ok(w)
    }

    fn list(&mut self) -> Result<W, String> {
        let (outer, line) = (self.mode, self.line);
        let (mut items, mut dot) = (Vec::new(), None);
        let result = loop {
            if !self.skip_blank() { break Err(self.error("unclosed '('")) }
            if self.peek() == Some(b')') {
                self.pos += 1;
                if outer == Mode::Code && let Err(e) = arity(items.first().and_then(|&h| super::name(h)), items.len(), line) { break Err(e) }
                // As data, a bare dot before the last form makes that form the tail.
                let tail = if outer == Mode::Data && dot.is_some_and(|d| d > 0 && d + 2 == items.len()) { items.drain(items.len() - 2..).next_back() } else { None };
                break self.list_of(items, tail.unwrap_or(W::NIL));
            }
            if self.src[self.pos..].starts_with(b". ") { dot = Some(items.len()) }
            match self.form() {
                Ok(item) => { if items.is_empty() { self.mode = outer.under(super::name(item)) } items.push(item) }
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
                b'\n' => { self.line += 1; out.push(b) }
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
        while self.peek().is_some_and(|b| !b.is_ascii_whitespace() && !DELIMITERS.contains(&b)) { self.pos += 1 }
        let text = std::str::from_utf8(&self.src[start..self.pos]).map_err(|_| self.error("atom is not UTF-8"))?;
        Ok(match text {
            "nil" if self.mode != Mode::Code => W::NIL,
            "#t" => W::TRUE,
            "#f" => W::FALSE,
            _ => match number(text) {
                Some(Ok(i)) => match W::small(i) { Some(w) => w, None => { let w = self.cell(K_INT64, 1)?; mem::set(w, 1, W(i as u64)); w } },
                Some(Err(f)) => W::float(f),
                None => self.name(text.as_bytes())?,
            },
        })
    }
}

/// An int, or a float as the error side, if TEXT is a number.
fn number(text: &str) -> Option<Result<i64, f64>> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if !digits.starts_with(|c: char| c.is_ascii_digit()) { return None }
    let int = match digits.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok().map(|u| if negative { (u as i64).wrapping_neg() } else { u as i64 }),
        None => text.parse::<i64>().ok(),
    };
    match (int, text.parse::<f64>()) { (Some(i), _) => Some(Ok(i)), (None, Ok(f)) => Some(Err(f)), (None, Err(_)) => None }
}
