//! The machine ops (`%name`), one table of (name, operand count, function). The count is checked when
//! a program is converted, so a function sees exactly its operands; a wrong operand type is a fault.
//! Operands and results are words (`mem::W`); an op that allocates may stop with `Fault::Refill`, and
//! is retried once the QC collector has refilled the heap, so an op does nothing before it allocates.
//! `%peek`, `%poke`, `%peek8`, `%poke8`, `%ptr?`, `%addr`, `%state` and `%madvise` are the raw memory
//! the collector (qc/kernel/heap.qc) is written with.

use std::io::Write;

use super::mem::{self, Fault, K_BLOCK, K_CLO, K_KONT, K_PAIR, K_STR, Mem, STR_HASH, STR_LEN, W};
use super::show_w;

pub type OpFn = fn(&Mem, &[W]) -> Result<W, Fault>;

/// How an op runs: its plain function, a block load or store, or an int or float row with its inlined
/// function for the bytecode VM (comparisons give 1 or 0).
#[derive(Clone, Copy)]
pub enum Shape { Plain, Load, Store, Int(fn(i64, i64) -> i64), Flt(fn(f64, f64) -> W) }

/// Each op's name, its operand count, and its function.
pub const OPS: &[(&str, usize, OpFn, Shape)] = &[
    ("%add", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_add(int(m, a[1])?)), Shape::Int(i64::wrapping_add)),
    ("%sub", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_sub(int(m, a[1])?)), Shape::Int(i64::wrapping_sub)),
    ("%mul", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_mul(int(m, a[1])?)), Shape::Int(i64::wrapping_mul)),
    ("%div", 2, |m, a| m.mk_int(int(m, a[0])?.checked_div(int(m, a[1])?).ok_or("division by zero")?), Shape::Plain),
    ("%rem", 2, |m, a| m.mk_int(int(m, a[0])?.checked_rem(int(m, a[1])?).ok_or("division by zero")?), Shape::Plain),
    ("%and", 2, |m, a| m.mk_int(int(m, a[0])? & int(m, a[1])?), Shape::Int(|x, y| x & y)),
    ("%or", 2, |m, a| m.mk_int(int(m, a[0])? | int(m, a[1])?), Shape::Int(|x, y| x | y)),
    ("%xor", 2, |m, a| m.mk_int(int(m, a[0])? ^ int(m, a[1])?), Shape::Int(|x, y| x ^ y)),
    ("%shl", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_shl(int(m, a[1])? as u32)), Shape::Plain),
    ("%shr", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_shr(int(m, a[1])? as u32)), Shape::Plain),
    ("%neg", 1, |m, a| m.mk_int(int(m, a[0])?.wrapping_neg()), Shape::Plain),
    ("%lt", 2, |m, a| Ok(W::bool(int(m, a[0])? < int(m, a[1])?)), Shape::Int(|x, y| i64::from(x < y))),
    ("%le", 2, |m, a| Ok(W::bool(int(m, a[0])? <= int(m, a[1])?)), Shape::Int(|x, y| i64::from(x <= y))),
    ("%eq", 2, |m, a| Ok(W::bool(int(m, a[0])? == int(m, a[1])?)), Shape::Int(|x, y| i64::from(x == y))),
    ("%fadd", 2, |_, a| Ok(W::float(flt(a[0])? + flt(a[1])?)), Shape::Flt(|x, y| W::float(x + y))),
    ("%fsub", 2, |_, a| Ok(W::float(flt(a[0])? - flt(a[1])?)), Shape::Flt(|x, y| W::float(x - y))),
    ("%fmul", 2, |_, a| Ok(W::float(flt(a[0])? * flt(a[1])?)), Shape::Flt(|x, y| W::float(x * y))),
    ("%fdiv", 2, |_, a| Ok(W::float(flt(a[0])? / flt(a[1])?)), Shape::Flt(|x, y| W::float(x / y))),
    ("%flt", 2, |_, a| Ok(W::bool(flt(a[0])? < flt(a[1])?)), Shape::Flt(|x, y| W::bool(x < y))),
    ("%feq", 2, |_, a| Ok(W::bool(flt(a[0])? == flt(a[1])?)), Shape::Flt(|x, y| W::bool(x == y))),
    ("%i2f", 1, |m, a| Ok(W::float(int(m, a[0])? as f64)), Shape::Plain),
    ("%f2i", 1, |m, a| m.mk_int(flt(a[0])? as i64), Shape::Plain),
    ("%alloc", 1, |m, a| {
        let n = usize::try_from(int(m, a[0])?).map_err(|_| "negative block size")?;
        let b = m.alloc(K_BLOCK, n)?;
        for i in 1..=n { mem::set(b, i, W::ZERO) }
        Ok(b)
    }, Shape::Plain),
    ("%load", 2, |m, a| Ok(mem::get(a[0], cell(m, a[0], a[1])?)), Shape::Load),
    ("%store", 3, |m, a| { mem::set(a[0], cell(m, a[0], a[1])?, a[2]); Ok(a[2]) }, Shape::Store),
    ("%len", 1, |m, a| { block(m, a[0])?; Ok(W::uint(mem::size_of(a[0]) as u64)) }, Shape::Plain),
    ("%eq?", 2, |m, a| Ok(W::bool(same(m, a[0], a[1]))), Shape::Plain),
    ("%hash", 1, |m, a| Ok(W::uint(hash(m, a[0]))), Shape::Plain),
    ("%kind", 1, |m, a| Ok(m.kinds[kind(m, a[0])]), Shape::Plain),
    ("%symcat", 2, |m, a| m.alloc_str(&[sym(m, a[0])?, sym(m, a[1])?].concat()), Shape::Plain),
    ("%symbytes", 1, |m, a| m.alloc_str(&bytes_text(m, a[0])?), Shape::Plain),
    ("%symbyte", 2, |m, a| { let i = usize::try_from(int(m, a[1])?).unwrap_or(usize::MAX); Ok(W::small(sym(m, a[0])?.get(i).map_or(-1, |&b| i64::from(b))).unwrap_or(W::ZERO)) }, Shape::Plain),
    // The first index at or after from where needle starts in s, or -1; the bytes i..j of s (clamped).
    ("%find", 3, |m, a| { let (s, n) = (sym(m, a[0])?, sym(m, a[1])?); let from = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len());
        Ok(W::small(s[from..].windows(n.len().max(1)).position(|w| w == n).map_or(-1, |i| (i + from) as i64)).unwrap_or(W::ZERO)) }, Shape::Plain),
    ("%slice", 3, |m, a| { let s = sym(m, a[0])?; let j = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len()); let i = usize::try_from(int(m, a[1])?).unwrap_or(0).min(j);
        let b = s[i..j].to_vec(); m.alloc_str(&b) }, Shape::Plain),
    // A string's byte count; a new string of n zero bytes; byte i set to b (only on a string just made).
    ("%byte-len", 1, |m, a| Ok(W::uint(sym(m, a[0])?.len() as u64)), Shape::Plain),
    ("%bytes-new", 1, |m, a| { let n = usize::try_from(int(m, a[0])?).ok().filter(|&n| (n as u64) < mem::HDR_SIZE_MASK).ok_or("bad string size")?; m.alloc_str(&vec![0; n]) }, Shape::Plain),
    ("%byte-set", 3, |m, a| {
        let i = usize::try_from(int(m, a[1])?).ok().filter(|&i| i < sym(m, a[0]).map_or(0, <[u8]>::len)).ok_or("string index out of range")?;
        // SAFETY: i is below the string's byte count; the string's bytes are its own words.
        unsafe { *mem::slot_ptr(a[0], mem::STR_BYTES).cast::<u8>().add(i) = int(m, a[2])? as u8 }
        mem::set(a[0], STR_HASH, W::ZERO);
        Ok(a[2])
    }, Shape::Plain),
    // The float a decimal numeral spells (digits, a point, an exponent), correctly rounded; () when it spells none.
    ("%sym2f", 1, |m, a| { let t = std::str::from_utf8(sym(m, a[0])?).unwrap_or(""); Ok(t.parse::<f64>().ok().filter(|_| t.bytes().all(|c| c.is_ascii_digit() || b".eE+-".contains(&c))).map_or(W::NIL, W::float)) }, Shape::Plain),
    ("%f2sym", 1, |m, a| m.alloc_str(format!("{:e}", flt(a[0])?).as_bytes()), Shape::Plain),
    ("%fpow", 2, |_, a| Ok(W::float(flt(a[0])?.powf(flt(a[1])?))), Shape::Plain),
    ("%frem", 2, |_, a| Ok(W::float(flt(a[0])? % flt(a[1])?)), Shape::Plain),
    ("%ffloor", 1, |_, a| Ok(W::float(flt(a[0])?.floor())), Shape::Plain),
    // Machine float instructions: sqrt (sqrtsd), rounding to single precision (cvtsd2ss), and a double's
    // bits as an int and back (movq). The math library's other functions are QC (qc/kernel/lib).
    ("%fsqrt", 1, |_, a| Ok(W::float(flt(a[0])?.sqrt())), Shape::Plain),
    ("%f32", 1, |_, a| Ok(W::float(f64::from(flt(a[0])? as f32))), Shape::Plain),
    ("%fbits", 1, |m, a| m.mk_int(flt(a[0])?.to_bits() as i64), Shape::Plain),
    ("%bitsf", 1, |m, a| Ok(W::float(f64::from_bits(int(m, a[0])? as u64))), Shape::Plain),
    ("%car", 1, |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CAR)), Shape::Plain),
    ("%cdr", 1, |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CDR)), Shape::Plain),
    ("%cons", 2, |m, a| { let p = m.alloc(K_PAIR, 2)?; mem::set(p, mem::PAIR_CAR, a[0]); mem::set(p, mem::PAIR_CDR, a[1]); Ok(p) }, Shape::Plain),
    ("%null?", 1, |_, a| Ok(W::bool(a[0] == W::NIL)), Shape::Plain),
    ("%write", 2, |m, a| { if int(m, a[0])? == 2 { eprintln!("{}", show_w(a[1])) } else { println!("{}", show_w(a[1])) } Ok(W::ZERO) }, Shape::Plain),
    ("%exit", 1, |m, a| { let _ = std::io::stdout().flush(); std::process::exit(int(m, a[0])? as i32) }, Shape::Plain),
    ("%sys-read", 1, super::sys::read, Shape::Plain),
    ("%sys-write", 2, super::sys::write, Shape::Plain),
    ("%sys-list", 1, super::sys::list_dir, Shape::Plain),
    ("%sys-clock", 0, super::sys::clock, Shape::Plain),
    ("%sys-args", 0, super::sys::args, Shape::Plain),
    ("%sys-run", 2, super::sys::run, Shape::Plain),
    ("%sys-result", 2, super::sys::result, Shape::Plain),
    ("%sys-show", 1, super::sys::show, Shape::Plain),
    ("%sys-parse", 1, super::sys::parse, Shape::Plain),
    ("%sys-pack", 3, super::sys::pack, Shape::Plain),
    ("%sys-eval", 3, super::sys::eval, Shape::Plain),
    ("%sys-count", 2, super::sys::count, Shape::Plain),
    ("%sys-value", 1, super::sys::value, Shape::Plain),
    ("%sys-text", 1, super::sys::show_text, Shape::Plain),
    ("%sys-set-args", 1, super::sys::set_args_op, Shape::Plain),
    ("%sys-cd", 1, super::sys::cd, Shape::Plain),
    ("%sys-out", 2, super::sys::out, Shape::Plain),
    ("%sys-load", 3, super::sys::load, Shape::Plain),
    ("%sys-mtime", 1, super::sys::mtime, Shape::Plain),
    ("%sys-save", 2, super::sys::save, Shape::Plain),
    ("%sys-remove", 1, super::sys::remove, Shape::Plain),
    ("%sys-allocated", 0, super::sys::allocated, Shape::Plain),
    ("%sys-lock", 1, super::sys::lock, Shape::Plain),
    ("%sys-rename", 2, super::sys::rename, Shape::Plain),
    ("%now", 0, |m, _| m.mk_int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)), Shape::Plain),
    ("%clock", 0, |_, _| Ok(W::float(clock_start().elapsed().as_secs_f64())), Shape::Plain),
    // Raw memory: the word or byte at an address (an int), the word stored, the address of a pointer.
    // SAFETY of all four: only the collector uses them, on addresses inside the regions `Mem` mapped.
    ("%peek", 1, |m, a| Ok(W(unsafe { *(addr(m, a[0])? as *const u64) })), Shape::Plain),
    ("%poke", 2, |m, a| { unsafe { *(addr(m, a[0])? as *mut u64) = a[1].0 } Ok(a[1]) }, Shape::Plain),
    ("%peek8", 1, |m, a| Ok(W::uint(u64::from(unsafe { *(addr(m, a[0])? as *const u8) }))), Shape::Plain),
    ("%poke8", 2, |m, a| { unsafe { *(addr(m, a[0])? as *mut u8) = int(m, a[1])? as u8 } Ok(a[1]) }, Shape::Plain),
    ("%ptr?", 1, |_, a| Ok(W::bool(a[0].is_ptr())), Shape::Plain),
    ("%addr", 1, |_, a| Ok(W::uint(a[0].payload())), Shape::Plain),
    ("%state", 0, |m, _| Ok(W::uint(m.state_addr())), Shape::Plain),
    ("%madvise", 2, |m, a| {
        // SAFETY: the collector passes a whole free block of the heap region.
        unsafe { libc::madvise(addr(m, a[0])? as *mut libc::c_void, addr(m, a[1])? as usize, libc::MADV_DONTNEED) };
        Ok(W::ZERO)
    }, Shape::Plain),
];

/// The process's clock: the time since the first call of `%clock`.
fn clock_start() -> &'static std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now)
}

/// The index in `OPS` of the op named `name`: the bytecode opcode of that op.
pub fn find(name: &str) -> Option<usize> {
    OPS.iter().position(|(n, _, _, _)| *n == name)
}

fn int(m: &Mem, w: W) -> Result<i64, String> {
    m.int(w).ok_or_else(|| format!("expected an int, got {}", show_w(w)))
}

fn addr(m: &Mem, w: W) -> Result<u64, String> { Ok(int(m, w)? as u64) }

fn flt(w: W) -> Result<f64, String> {
    if w.is_float() { Ok(w.as_float()) } else { Err(format!("expected a float, got {}", show_w(w))) }
}

fn block(m: &Mem, w: W) -> Result<W, String> {
    if m.is(w, K_BLOCK) { Ok(w) } else { Err(format!("expected a heap block, got {}", show_w(w))) }
}

/// The word index of cell `i` of block `p` (its header is word 0), checked.
#[inline(always)]
pub fn cell(m: &Mem, p: W, i: W) -> Result<usize, String> {
    let n = mem::size_of(block(m, p)?);
    usize::try_from(int(m, i)?).ok().filter(|&k| k < n).map(|k| k + 1).ok_or_else(|| "block index out of range".into())
}

fn pair(m: &Mem, w: W) -> Result<W, String> {
    if m.is(w, K_PAIR) { Ok(w) } else { Err(format!("expected a pair, got {}", show_w(w))) }
}

/// The bytes of a list of byte codes (a Lua string's bytes as KQ ints).
fn bytes_text(m: &Mem, mut w: W) -> Result<Vec<u8>, String> {
    let mut text = Vec::new();
    while m.is(w, K_PAIR) {
        text.push(u8::try_from(int(m, mem::get(w, mem::PAIR_CAR))?).map_err(|_| "symbol byte out of range")?);
        w = mem::get(w, mem::PAIR_CDR);
    }
    Ok(text)
}

/// The bytes of the symbol (string) `w`.
fn sym<'a>(m: &Mem, w: W) -> Result<&'a [u8], String> {
    match w {
        _ if m.is(w, K_STR) => Ok(mem::str_bytes(w)),
        // The booleans are constants that are symbols too: their text is their name.
        W::TRUE => Ok(b"#t"),
        W::FALSE => Ok(b"#f"),
        _ => Err(format!("expected a symbol, got {}", show_w(w))),
    }
}

/// The index in `KINDS` of the kind of `w`.
fn kind(m: &Mem, w: W) -> usize {
    if w.is_small() { 0 } else if w.is_float() { 1 } else if w == W::FALSE || w == W::TRUE { 4 } else if !w.is_ptr() { 5 } else {
        match mem::kind_of(w) {
            K_BLOCK => 2,
            K_STR => 4,
            K_CLO | K_KONT => 3,
            K_PAIR => 6,
            _ => if m.int(w).is_some() { 0 } else { 5 },
        }
    }
}

/// A hash that agrees with `same`, within the int payload: an int is itself, a string hashes its bytes
/// (the same in every run), an object its address (objects do not move), a float or nil 0.
fn hash(m: &Mem, w: W) -> u64 {
    const MASK: u64 = (1 << 47) - 1;
    if let Some(i) = m.int(w) { return mix(i as u64) & MASK }
    if m.is(w, K_STR) {
        // The hash is computed once and kept in the string (0: not yet; a hash of 0 is kept as 1).
        let h = mem::get(w, STR_HASH).payload();
        if h != 0 { return h }
        let h = (mix(mem::str_bytes(w).iter().fold(0xcbf2_9ce4_8422_2325, |h: u64, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))) & MASK).max(1);
        mem::set(w, STR_HASH, W::uint(h));
        return h;
    }
    // a float by its bits, +0 and -0 alike (they are the same key)
    if w.is_float() { return mix(if w.as_float() == 0.0 { 0 } else { w.0 }) & MASK }
    if w.is_ptr() { mix(m.region_offset(w.payload())) & MASK } else { 0 }
}

/// The murmur3 finalizer: every input bit reaches every output bit, so keys that differ only in high
/// bits (i * 2^20) or low ones (i + 0.5) spread over a power-of-2 table.
fn mix(x: u64) -> u64 {
    let x = (x ^ x >> 33).wrapping_mul(0xff51_afd7_ed55_8ccd);
    let x = (x ^ x >> 33).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ x >> 33
}

/// Identity for objects; value equality for numbers and strings (symbols).
fn same(m: &Mem, a: W, b: W) -> bool {
    if a.is_float() && b.is_float() { return a.as_float() == b.as_float() }
    if a == b { return true }
    if m.is(a, K_STR) && m.is(b, K_STR) { return mem::get(a, STR_LEN) == mem::get(b, STR_LEN) && mem::str_bytes(a) == mem::str_bytes(b) }
    matches!((m.int(a), m.int(b)), (Some(x), Some(y)) if x == y)
}
