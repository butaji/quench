use std::collections::HashMap;

use crate::mem::{self, K_INT64, K_PAIR, Mem, W};

const DELIMITERS: &[u8] = b"();\"";

/// The one reader places what it reads as words of M: in its static region (code and data that live as long as M), or in its
/// heap (%sys-parse). Names are placed once each, so two equal names are one word.
struct Reader<'s, 'm> { src: &'s [u8], pos: usize, line: u32, data: bool, m: &'m Mem, heap: bool, names: HashMap<Vec<u8>, W> }

/// Reads SRC as code: a string is (quote "s") and nil a name, and what is quoted is data.
pub fn read_into(m: &Mem, heap: bool, src: &[u8]) -> Result<Vec<W>, String> {
    let mut r = Reader { src, pos: 0, line: 1, data: false, m, heap, names: HashMap::new() };
    let mut forms = Vec::new();
    while r.skip_blank() { forms.push(r.form()?) }
    Ok(forms)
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
            Some(b'"') => {
                self.pos += 1;
                let s = self.string()?;
                let s = self.name(&s)?;
                if !self.data { let q = self.name(b"quote")?; self.list_of(vec![q, s], W::NIL) } else { Ok(s) }
            }
            _ => self.atom(),
        }
    }

    fn list(&mut self) -> Result<W, String> {
        let outer = self.data;
        let (mut items, mut dot) = (Vec::new(), None);
        let result = loop {
            if !self.skip_blank() { break Err(self.error("unclosed '('")) }
            if self.peek() == Some(b')') {
                self.pos += 1;
                // As data, a bare dot before the last form makes that form the tail.
                let tail = if outer && dot.is_some_and(|d| d > 0 && d + 2 == items.len()) { items.drain(items.len() - 2..).next_back() } else { None };
                break self.list_of(items, tail.unwrap_or(W::NIL));
            }
            if self.src[self.pos..].starts_with(b". ") { dot = Some(items.len()) }
            match self.form() {
                Ok(item) => { if items.is_empty() { self.data = outer || crate::kernel::name(item) == Some("quote") } items.push(item) }
                Err(e) => break Err(e),
            }
        };
        self.data = outer;
        result
    }

    fn string(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let b = self.peek().ok_or_else(|| self.error("unclosed string"))?;
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' if self.peek() == Some(b'\n') => { self.line += 1; self.pos += 1; while self.peek() == Some(b' ') { self.pos += 1 } }
                b'\\' => out.push(self.escape()?),
                _ => { self.line += u32::from(b == b'\n'); out.push(b) }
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
            "nil" if self.data => W::NIL,
            "#t" => W::TRUE,
            "#f" => W::FALSE,
            "#true" => W::TRUE,
            "#false" => W::FALSE,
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
