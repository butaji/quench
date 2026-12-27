//! Reads and writes QC, and puts a program into the prelude it is walked in.
use crate::{mem, walk};
use crate::mem::{K_BLOCK, K_CLO, K_INT64, K_PAIR, K_STR};
pub use crate::mem::{Mem, W};

/// Reads SRC as code into the static region of M.
pub fn read(m: &Mem, src: &[u8]) -> Result<Vec<W>, String> { crate::read::read_into(m, false, src) }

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

fn host_layout() -> String {
    let page = match unsafe { libc::sysconf(libc::_SC_PAGESIZE) } { n if n > 0 => n as u64, _ => 4096 };
    let mac = cfg!(target_os = "macos");
    mem::LAYOUT.replace("(TARGET-ARCH 0)", &format!("(TARGET-ARCH {})", u8::from(cfg!(target_arch = "aarch64"))))
        .replace("(TARGET-OS 0)", &format!("(TARGET-OS {})", u8::from(mac)))
        .replace("(CODE-BASE 1342177280)", if mac { "(CODE-BASE 87960930222080)" } else { "(CODE-BASE 1342177280)" })
        .replace("(START-AT 268435456)", if mac { "(START-AT 17592186044416)" } else { "(START-AT 268435456)" })
        .replace("(PAGE-SIZE 4096)", &format!("(PAGE-SIZE {page})")).replace("(PAGE-SHIFT 12)", &format!("(PAGE-SHIFT {})", page.trailing_zeros()))
}

fn prelude() -> Result<[String; 2], String> {
    Ok([source("qc/kernel/shape.qc")?, format!("{}{}{}", host_layout(), source("qc/kernel/heap.qc")?, source("qc/kernel/os.qc")?)])
}

/// The program SRC inside the prelude, as one text.
fn whole(src: &[u8]) -> Result<String, String> {
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    Ok(prelude()?.iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)")))
}

/// Walks the program SRC and gives its value as SAY makes it a text.
pub fn run_source(src: &[u8], say: fn(W) -> String) -> Result<String, String> {
    let m = Mem::new();
    let [form] = read(&m, whole(src)?.as_bytes())?[..] else { return Err("a program is one expression".into()) };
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

pub fn write_w(w: W, readable: bool, out: &mut String) { Writer { out, readable }.go(w) }

struct Writer<'a> { out: &'a mut String, readable: bool }

impl Writer<'_> {
    fn go(&mut self, w: W) {
        use std::fmt::Write;
        if w.is_small() { let _ = write!(self.out, "{}", w.small_of()); return }
        if w.is_float() { return self.out.push_str(&float_text(w.as_float())) }
        if w == W::FALSE || w == W::TRUE { return self.out.push_str(if w == W::TRUE { "#true" } else { "#false" }) }
        if !w.is_ptr() { return self.out.push_str("()") }
        match mem::kind_of(w) {
            K_PAIR => {
                let mut end = w;
                for (i, x) in each(&mut end).enumerate() { self.out.push(if i == 0 { '(' } else { ' ' }); self.go(x) }
                if end != W::NIL { self.out.push_str(" . "); self.go(end) }
                self.out.push(')')
            }
            K_STR => self.text(mem::str_bytes(w)),
            K_INT64 => { let _ = write!(self.out, "{}", mem::get(w, 1).0 as i64); }
            K_BLOCK => { let _ = write!(self.out, "#<block {}>", mem::size_of(w)); }
            K_CLO => self.out.push_str("#<fn>"),
            _ => self.out.push_str("#<object>"),
        }
    }

    fn text(&mut self, b: &[u8]) { if self.readable { self.word(b) } else { self.out.push_str(&String::from_utf8_lossy(b)) } }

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
}
