mod mem;
pub mod native;
mod ops;
mod read;
pub mod image;
pub mod sys;
mod walk;

use std::collections::HashMap;

pub type Fixed = std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>;
/// The hash of the tables a program makes at its start: FNV-1a, ended so that a word of zeros in front still spreads.
pub type Quick = std::hash::BuildHasherDefault<Fnv>;
#[derive(Default)]
pub struct Fnv(u64);
impl std::hash::Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) { self.0 = bytes.iter().fold(self.0, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) }
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 32 }
}

use mem::{K_BLOCK, K_CLO, K_INT64, K_PAIR, K_STR};
pub use mem::{Mem, W};

thread_local! {
    static ALLOCATED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Reads SRC as code into the static region of M.
pub fn read(m: &Mem, src: &[u8]) -> Result<Vec<W>, String> { read::read_into(m, false, false, src) }

/// The items of the list W, up to its first tail that is not a pair, and that tail.
pub fn items_to(mut w: W) -> (Vec<W>, W) { let xs = each(&mut w).collect(); (xs, w) }

/// Takes the items off the list W one at a time, down to that tail.
#[inline(always)]
pub fn each(w: &mut W) -> impl Iterator<Item = W> { std::iter::from_fn(|| pair(*w).then(|| { let x = mem::get(*w, mem::PAIR_CAR); *w = mem::get(*w, mem::PAIR_CDR); x })) }

#[inline(always)]
pub fn pair(w: W) -> bool { w.is_ptr() && mem::kind_of(w) == K_PAIR }

pub fn car(w: W) -> W { if pair(w) { mem::get(w, mem::PAIR_CAR) } else { W::NIL } }

pub fn cdr(w: W) -> W { if pair(w) { mem::get(w, mem::PAIR_CDR) } else { W::NIL } }

pub fn items(w: W) -> Vec<W> { items_to(w).0 }

pub fn name(w: W) -> Option<&'static str> { if w.is_ptr() && mem::kind_of(w) == K_STR { std::str::from_utf8(mem::str_bytes(w)).ok() } else { None } }

#[inline(always)]
pub fn int(w: W) -> Option<i64> { if w.is_small() { Some(w.small_of()) } else if w.is_ptr() && mem::kind_of(w) == K_INT64 { Some(mem::get(w, 1).0 as i64) } else { None } }

static ROOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_root(path: &str) { let _ = ROOT.set(path.to_string()); }

pub fn files(group: &str) -> Result<Vec<String>, String> {
    let m = Mem::new();
    let rows = read(&m, source("qc/files.qc")?.as_bytes())?.into_iter().flat_map(items).map(items);
    Ok(rows.filter(|r| r.first().is_some_and(|&h| name(h) == Some(group))).flat_map(|r| r[1..].iter().map(|&f| show(f)).collect::<Vec<_>>()).collect())
}

pub fn source(rel: &str) -> Result<String, String> {
    let root = ROOT.get_or_init(|| std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_string_lossy().into_owned())).unwrap_or_default());
    std::fs::read_to_string(format!("{root}/{rel}")).map_err(|e| format!("{rel}: {e}"))
}

fn prelude() -> Result<[String; 2], String> {
    Ok([source("qc/kernel/shape.qc")?, format!("{LAYOUT}{}", source("qc/kernel/heap.qc")?)])
}

const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");

pub fn allocated_words() -> u64 { ALLOCATED.get() }

/// The program SRC inside the prelude, as one form in M. (whole TERM) has a prelude of its own.
fn whole(m: &Mem, src: &[u8]) -> Result<W, String> {
    if src.starts_with(b"(whole ") { return Ok(car(cdr(read(m, src)?[0]))) }
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    let text = prelude()?.iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)"));
    if let [form] = read(m, text.as_bytes())?[..] { Ok(form) } else { Err("a program is one expression".into()) }
}

/// What a walk may allocate before it collects: its collector is walked too, so a collection costs many times its room.
const WALK_ROOM: u64 = 1 << 28;

/// Walks the program SRC and gives its value as SAY makes it a text.
pub fn run_source(src: &[u8], say: fn(W) -> String) -> Result<String, String> {
    let m = Mem::new();
    let roomy = (!src.starts_with(b"(whole ")).then(|| [format!("(let ((room (heap-budget! {WALK_ROOM}))) ").as_bytes(), src, b"\n)"].concat());
    let form = whole(&m, roomy.as_deref().unwrap_or(src))?;
    walk::run(form, m, say)
}

/// A value an entry returns: (error . WHY) is a failure, anything else is its text.
pub fn outcome(w: W) -> Result<String, String> {
    if name(car(w)) == Some("error") { Err(show(cdr(w))) } else { Ok(show(w)) }
}

/// A name that is written as it stands: no other reading starts with its first byte, and no byte of it ends a word.
fn plain(b: &[u8]) -> bool {
    b.first().is_some_and(|c| (c.is_ascii_alphabetic() && !b"iInN".contains(c)) || *c == b'%') && b.iter().all(|c| c.is_ascii_graphic() && !matches!(c, b'(' | b')' | b'"' | b';' | b'\'' | b'`' | b',' | b'\\'))
}

fn needs_literal(s: &str) -> bool {
    s.is_empty() || s == "nil" || s == "." || s.starts_with('#') || s.chars().any(|c| c.is_whitespace() || "()\";'`,\\".contains(c)) || (s.starts_with(|c: char| "+-.iInN".contains(c)) && s.parse::<f64>().is_ok())
        || s.trim_start_matches(['+', '-']).trim_start_matches('.').starts_with(|c: char| c.is_ascii_digit())
}

fn float_text(f: f64) -> String { if f.is_infinite() { format!("{:?}e999", f.signum()) } else { format!("{f:?}") } }

pub fn show(w: W) -> String { let mut s = String::new(); write_w(w, false, &mut s); s }

pub fn write(w: W) -> String { let mut s = String::new(); write_w(w, true, &mut s); s }

pub fn write_w(w: W, readable: bool, out: &mut String) { Writer { out, readable, kept: &[], labels: None }.go(w) }

/// The text B as it is written readably.
pub fn write_text(b: &[u8]) -> String { let mut out = String::new(); Writer { out: &mut out, readable: true, kept: &[], labels: None }.text(b); out }

/// Writes W readably with each (%sys-kept N) in place of the text KEPT[N].
pub fn write_kept(w: W, kept: &[String], out: &mut String) { Writer { out, readable: true, kept, labels: None }.go(w) }

/// Blocks reached more than once inside a block get a label, so shared and cyclic data keep their shape.
struct Writer<'a> { out: &'a mut String, readable: bool, kept: &'a [String], labels: Option<(HashMap<u64, u32>, HashMap<u64, u32>)> }

impl Writer<'_> {
    fn go(&mut self, w: W) {
        use std::fmt::Write;
        if w.is_small() { let _ = write!(self.out, "{}", w.small_of()); return }
        if w.is_float() { return self.out.push_str(&float_text(w.as_float())) }
        if w == W::FALSE || w == W::TRUE { return self.out.push_str(if w == W::TRUE { "#t" } else { "#f" }) }
        if !w.is_ptr() { return self.out.push_str("()") }
        match mem::kind_of(w) {
            K_PAIR => {
                if !self.kept.is_empty() && name(car(w)) == Some("%sys-kept") && let Some(n) = int(car(cdr(w))) {
                    return self.out.push_str(self.kept.get(n as usize).map_or("()", String::as_str));
                }
                let mut end = w;
                for (i, x) in each(&mut end).enumerate() { self.out.push(if i == 0 { '(' } else { ' ' }); self.go(x) }
                if end != W::NIL { self.out.push_str(" . "); self.go(end) }
                self.out.push(')')
            }
            K_STR => self.text(mem::str_bytes(w)),
            K_INT64 => { let _ = write!(self.out, "{}", mem::get(w, 1).0 as i64); }
            K_BLOCK if !self.readable => { let _ = write!(self.out, "#<block {}>", mem::size_of(w)); }
            K_BLOCK => self.block(w),
            K_CLO => self.out.push_str("#<fn>"),
            _ => self.out.push_str("#<object>"),
        }
    }

    fn text(&mut self, b: &[u8]) {
        if !self.readable {
            return match std::str::from_utf8(b) { Ok(s) => self.out.push_str(s), Err(_) => self.out.push_str(&String::from_utf8_lossy(b)) }
        }
        self.word(b)
    }

    /// B as it reads back: apart from `text`, so that showing a text sets up nothing for this.
    #[inline(never)]
    fn word(&mut self, b: &[u8]) {
        if plain(b) { return self.out.extend(b.iter().map(|&c| c as char)) }
        match std::str::from_utf8(b) {
            Ok(s) if needs_literal(s) => { self.out.push('"'); self.out.push_str(&s.replace('\\', "\\\\").replace('"', "\\\"")); self.out.push('"') }
            Ok(s) => self.out.push_str(s),
            Err(_) => { self.out.push('"'); for &c in b { if c == b'"' || c == b'\\' { self.out.push('\\'); self.out.push(c as char) } else if (32..127).contains(&c) { self.out.push(c as char) } else { self.out.push_str(&format!("\\x{c:02x}")) } } self.out.push('"') }
        }
    }

    fn block(&mut self, w: W) {
        let top = self.labels.is_none();
        if top { let mut seen = HashMap::new(); scan(w, &mut seen); self.labels = Some((seen, HashMap::new())) }
        let Some((seen, labels)) = self.labels.as_mut() else { return };
        if let Some(l) = labels.get(&w.0) { self.out.push_str(&format!("#{l}#")) } else {
            if seen.get(&w.0).is_some_and(|&n| n > 1) { let l = labels.len() as u32; labels.insert(w.0, l); self.out.push_str(&format!("#{l}=")) }
            self.out.push_str("#[");
            for i in 1..=mem::size_of(w) { self.out.push(' '); self.go(mem::get(w, i)) }
            self.out.push_str(" ]");
        }
        if top { self.labels = None }
    }
}

fn scan(w: W, seen: &mut HashMap<u64, u32>) {
    if !w.is_ptr() { return }
    match mem::kind_of(w) {
        K_PAIR => { scan(mem::get(w, mem::PAIR_CAR), seen); scan(mem::get(w, mem::PAIR_CDR), seen) }
        K_BLOCK => {
            let n = seen.entry(w.0).or_insert(0);
            *n += 1;
            if *n == 1 { for i in 1..=mem::size_of(w) { scan(mem::get(w, i), seen) } }
        }
        _ => {}
    }
}

/// W, wherever it lives, as words of M's static region: a block reached twice is copied once.
pub fn copy(m: &Mem, w: W, seen: &mut HashMap<u64, W>) -> W {
    if !w.is_ptr() { return w }
    match mem::kind_of(w) {
        K_INT64 => { let b = m.alloc_static(K_INT64, 1); mem::set(b, 1, mem::get(w, 1)); b }
        // A text the running image holds is shared with the code made for it: names are compared by address first.
        K_STR => if m.is_static(w) { m.keep_str(mem::str_bytes(w), w); w } else { let s = m.static_str(mem::str_bytes(w)); ops::hash(m, s); s },
        K_PAIR => { let (a, d) = (copy(m, mem::get(w, mem::PAIR_CAR), seen), copy(m, mem::get(w, mem::PAIR_CDR), seen)); m.static_pair(a, d) }
        K_BLOCK => {
            if let Some(&c) = seen.get(&w.0) { return c }
            let c = m.alloc_static(K_BLOCK, mem::size_of(w));
            seen.insert(w.0, c);
            for i in 1..=mem::size_of(w) { let x = copy(m, mem::get(w, i), seen); mem::set(c, i, x) }
            c
        }
        _ => W::NIL,
    }
}
