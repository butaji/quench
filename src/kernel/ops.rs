
use std::io::Write;

use super::mem::{self, Fault, K_BLOCK, K_CLO, K_PAIR, K_STR, Mem, STR_HASH, STR_LEN, W};
use super::show;

pub type OpFn = fn(&Mem, &[W]) -> Result<W, Fault>;

pub const OPS: &[(&str, usize, OpFn)] = &[
    ("%add", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_add(int(m, a[1])?))),
    ("%sub", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_sub(int(m, a[1])?))),
    ("%mul", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_mul(int(m, a[1])?))),
    ("%div", 2, |m, a| m.mk_int(int(m, a[0])?.checked_div(int(m, a[1])?).ok_or("division by zero")?)),
    ("%rem", 2, |m, a| m.mk_int(int(m, a[0])?.checked_rem(int(m, a[1])?).ok_or("division by zero")?)),
    ("%and", 2, |m, a| m.mk_int(int(m, a[0])? & int(m, a[1])?)),
    ("%or", 2, |m, a| m.mk_int(int(m, a[0])? | int(m, a[1])?)),
    ("%xor", 2, |m, a| m.mk_int(int(m, a[0])? ^ int(m, a[1])?)),
    ("%shl", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_shl(int(m, a[1])? as u32))),
    ("%shr", 2, |m, a| m.mk_int(int(m, a[0])?.wrapping_shr(int(m, a[1])? as u32))),
    ("%neg", 1, |m, a| m.mk_int(int(m, a[0])?.wrapping_neg())),
    ("%lt", 2, |m, a| Ok(W::bool(int(m, a[0])? < int(m, a[1])?))),
    ("%le", 2, |m, a| Ok(W::bool(int(m, a[0])? <= int(m, a[1])?))),
    ("%eq", 2, |m, a| Ok(W::bool(int(m, a[0])? == int(m, a[1])?))),
    ("%fadd", 2, |_, a| Ok(W::float(flt(a[0])? + flt(a[1])?))),
    ("%fsub", 2, |_, a| Ok(W::float(flt(a[0])? - flt(a[1])?))),
    ("%fmul", 2, |_, a| Ok(W::float(flt(a[0])? * flt(a[1])?))),
    ("%fdiv", 2, |_, a| Ok(W::float(flt(a[0])? / flt(a[1])?))),
    ("%flt", 2, |_, a| Ok(W::bool(flt(a[0])? < flt(a[1])?))),
    ("%feq", 2, |_, a| Ok(W::bool(flt(a[0])? == flt(a[1])?))),
    ("%i2f", 1, |m, a| Ok(W::float(int(m, a[0])? as f64))),
    ("%f2i", 1, |m, a| m.mk_int(flt(a[0])? as i64)),
    ("%alloc", 1, |m, a| {
        let n = usize::try_from(int(m, a[0])?).map_err(|_| "negative block size")?;
        let b = m.alloc(K_BLOCK, n)?;
        for i in 1..=n { mem::set(b, i, W::ZERO) }
        Ok(b)
    }),
    ("%copy", 1, |m, a| {
        let k = if m.is(a[0], K_STR) { K_STR } else { mem::kind_of(block(m, a[0])?) };
        let n = mem::size_of(a[0]);
        let b = m.alloc(k, n)?;
        for i in 1..=n { mem::set(b, i, mem::get(a[0], i)) }
        Ok(b)
    }),
    ("%load", 2, |m, a| Ok(mem::get(a[0], cell(m, a[0], a[1])?))),
    ("%store", 3, |m, a| { mem::set(a[0], cell(m, a[0], a[1])?, a[2]); Ok(a[2]) }),
    ("%len", 1, |m, a| { block(m, a[0])?; Ok(W::uint(mem::size_of(a[0]) as u64)) }),
    ("%eq?", 2, |m, a| Ok(W::bool(same(m, a[0], a[1])))),
    ("%seg-run", 1, |_, a| Ok(super::native::seg_run(a[0]))),
    ("%seg-bind", 2, |_, a| Ok(super::native::seg_bind(a[0], a[1]))),
    ("%seg-ask", 0, |_, _| Ok(super::native::seg_ask())),
    ("%seg-exit", 1, |_, a| super::native::seg_exit(a[0])),
    ("%seg-suspend", 1, |m, a| super::native::seg_suspend(m, a[0])),
    ("%seg-resume", 2, |_, a| Ok(super::native::seg_resume(a[0], a[1]))),
    ("%seg-mark", 2, |_, a| Ok(super::native::seg_mark(a[0], a[1]))),
    ("%hash", 1, |m, a| Ok(W::uint(hash(m, a[0])))),
    ("%kind", 1, |m, a| Ok(m.kinds[kind(m, a[0])])),
    ("%symcat", 2, |m, a| m.alloc_cat(sym(m, a[0])?, sym(m, a[1])?).map(|w| ascii_if(w, ascii(m, a[0]) && ascii(m, a[1])))),
    ("%symbytes", 1, |m, a| m.alloc_str(&bytes_text(m, a[0])?)),
    ("%symbyte", 2, |m, a| { let i = usize::try_from(int(m, a[1])?).unwrap_or(usize::MAX); Ok(W::small(sym(m, a[0])?.get(i).map_or(-1, |&b| i64::from(b))).unwrap_or(W::ZERO)) }),
    ("%find", 3, |m, a| { let (s, n) = (sym(m, a[0])?, sym(m, a[1])?); let from = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len());
        Ok(W::small(s[from..].windows(n.len().max(1)).position(|w| w == n).map_or(-1, |i| (i + from) as i64)).unwrap_or(W::ZERO)) }),
    ("%slice", 3, |m, a| { let s = sym(m, a[0])?; let j = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len()); let i = usize::try_from(int(m, a[1])?).unwrap_or(0).min(j);
        m.alloc_str(&s[i..j]).map(|w| ascii_if(w, ascii(m, a[0]))) }),
    ("%byte-len", 1, |m, a| Ok(W::uint(sym(m, a[0])?.len() as u64))),
    ("%bytes-new", 1, |m, a| { let n = usize::try_from(int(m, a[0])?).ok().filter(|&n| (n as u64) < mem::HDR_SIZE_MASK).ok_or("bad string size")?; m.alloc_str(&vec![0; n]) }),
    ("%byte-set", 3, |m, a| {
        let i = usize::try_from(int(m, a[1])?).ok().filter(|&i| i < sym(m, a[0]).map_or(0, <[u8]>::len)).ok_or("string index out of range")?;
        unsafe { *mem::slot_ptr(a[0], mem::STR_BYTES).cast::<u8>().add(i) = int(m, a[2])? as u8 }
        mem::set(a[0], STR_HASH, W::ZERO);
        Ok(a[2])
    }),
    ("%sym2f", 1, |m, a| { let t = std::str::from_utf8(sym(m, a[0])?).unwrap_or(""); Ok(t.parse::<f64>().ok().filter(|_| t.bytes().all(|c| c.is_ascii_digit() || b".eE+-".contains(&c))).map_or(W::NIL, W::float)) }),
    ("%f2sym", 1, |m, a| m.alloc_str(format!("{:e}", flt(a[0])?).as_bytes())),
    ("%fpow", 2, |_, a| Ok(W::float(flt(a[0])?.powf(flt(a[1])?)))),
    ("%frem", 2, |_, a| Ok(W::float(flt(a[0])? % flt(a[1])?))),
    ("%ffloor", 1, |_, a| Ok(W::float(flt(a[0])?.floor()))),
    ("%fsqrt", 1, |_, a| Ok(W::float(flt(a[0])?.sqrt()))),
    ("%f32", 1, |_, a| Ok(W::float(f64::from(flt(a[0])? as f32)))),
    ("%fbits", 1, |m, a| m.mk_int(flt(a[0])?.to_bits() as i64)),
    ("%bitsf", 1, |m, a| Ok(W::float(f64::from_bits(int(m, a[0])? as u64)))),
    ("%car", 1, |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CAR))),
    ("%cdr", 1, |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CDR))),
    ("%cons", 2, |m, a| { let p = m.alloc(K_PAIR, 2)?; mem::set(p, mem::PAIR_CAR, a[0]); mem::set(p, mem::PAIR_CDR, a[1]); Ok(p) }),
    ("%null?", 1, |_, a| Ok(W::bool(a[0] == W::NIL))),
    ("%write", 2, |m, a| { if int(m, a[0])? == 2 { eprintln!("{}", show(a[1])) } else { println!("{}", show(a[1])) } Ok(W::ZERO) }),
    ("%exit", 1, |m, a| { let _ = std::io::stdout().flush(); std::process::exit(int(m, a[0])? as i32) }),
    ("%sys-read", 1, |m, a| std::fs::read(super::sys::arg(a, 0)).map_or(Ok(W::NIL), |b| m.alloc_str(&b))),
    ("%sys-write", 2, |m, a| std::fs::write(super::sys::arg(a, 0), super::sys::bytes(m, a[1])).map_or_else(|e| m.alloc_str(e.to_string().as_bytes()), |()| Ok(W::ZERO))),
    ("%sys-list", 1, super::sys::list_dir),
    ("%sys-clock", 0, |m, _| m.mk_int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))),
    ("%sys-args", 0, super::sys::args),
    ("%sys-run", 2, super::sys::run),
    ("%sys-result", 2, super::sys::result),
    ("%sys-show", 1, super::sys::show),
    ("%sys-parse", 1, super::sys::parse),
    ("%sys-eval", 3, super::sys::eval),
    ("%sys-value", 1, super::sys::value),
    ("%sys-text", 1, |m, a| m.alloc_str(super::show(a[0]).as_bytes())),
    ("%sys-set-args", 1, |_, a| {
        super::sys::set_args(&super::items(a[0]).into_iter().map(super::show).collect::<Vec<_>>());
        Ok(W::ZERO)
    }),
    ("%sys-env", 1, |m, a| std::env::var(super::show(a[0])).map_or(Ok(W::NIL), |v| m.alloc_str(v.as_bytes()))),
    ("%sys-out", 2, super::sys::out),
    ("%sys-load", 3, super::sys::load),
    ("%sys-mtime", 1, |m, a| m.mk_int(std::fs::metadata(super::sys::arg(a, 0)).and_then(|md| md.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(-1, |d| d.as_millis() as i64))),
    ("%sys-save", 2, super::sys::save),
    ("%sys-allocated", 0, |m, _| m.mk_int(super::allocated_words() as i64)),
    ("%sys-link", 1, |_, a| super::native::link(&super::sys::arg(a, 0)).map_err(Fault::Error)),
    ("%sys-emit", 1, |m, a| super::native::emit(m, a[0]).map_err(Fault::Error)),
    ("%sys-keep", 1, |m, a| { m.keep_str(a[0]); Ok(a[0]) }),
    // A C function by its name; its result is a C int. A text it takes ends in a zero byte unless its length goes with it.
    ("%sys-call", 2, |m, a| {
        let mut v = [0; 5];
        for (v, x) in v.iter_mut().zip(super::items(a[1])) { *v = if m.is(x, K_STR) { mem::str_bytes(x).as_ptr() as i64 } else { int(m, x)? } }
        let f: *const libc::c_void = match sym(m, a[0])? {
            b"unlink" => libc::unlink as _, b"rename" => libc::rename as _, b"chdir" => libc::chdir as _, b"open" => libc::open as _, b"flock" => libc::flock as _,
            b"socket" => libc::socket as _, b"setsockopt" => libc::setsockopt as _, b"bind" => libc::bind as _, b"listen" => libc::listen as _, b"accept" => libc::accept as _,
            b"poll" => libc::poll as _, b"read" => libc::read as _, b"send" => libc::send as _, _ => libc::close as _,
        };
        m.mk_int(i64::from(unsafe { std::mem::transmute::<*const libc::c_void, extern "C" fn(i64, i64, i64, i64, i64) -> i32>(f)(v[0], v[1], v[2], v[3], v[4]) }))
    }),
    ("%clock", 0, |_, _| Ok(W::float(clock_start().elapsed().as_secs_f64()))),
    ("%peek", 1, |m, a| Ok(W(unsafe { *(addr(m, a[0])? as *const u64) }))),
    ("%word", 1, |m, a| Ok(W(unsafe { *(addr(m, a[0])? as *const u64) }))),
    ("%poke", 2, |m, a| { unsafe { *(addr(m, a[0])? as *mut u64) = a[1].0 } Ok(a[1]) }),
    ("%peek8", 1, |m, a| Ok(W::uint(u64::from(unsafe { *(addr(m, a[0])? as *const u8) })))),
    ("%poke8", 2, |m, a| { unsafe { *(addr(m, a[0])? as *mut u8) = int(m, a[1])? as u8 } Ok(a[1]) }),
    ("%ptr?", 1, |_, a| Ok(W::bool(a[0].is_ptr()))),
    ("%addr", 1, |_, a| Ok(W::uint(a[0].payload()))),
    ("%state", 0, |m, _| Ok(W::uint(m.state_addr()))),
    ("%madvise", 2, |m, a| {
        unsafe { libc::madvise(addr(m, a[0])? as *mut libc::c_void, addr(m, a[1])? as usize, libc::MADV_DONTNEED) };
        Ok(W::ZERO)
    }),
];

fn clock_start() -> &'static std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now)
}

pub fn find(name: &str) -> Option<usize> {
    OPS.iter().position(|(n, _, _)| *n == match name { "%slot" => "%load", "%slot!" => "%store", _ => name })
}

fn int(m: &Mem, w: W) -> Result<i64, String> {
    m.int(w).ok_or_else(|| format!("expected an int, got {}", show(w)))
}

fn addr(m: &Mem, w: W) -> Result<u64, String> { Ok(int(m, w)? as u64) }

fn flt(w: W) -> Result<f64, String> {
    if w.is_float() { Ok(w.as_float()) } else { Err(format!("expected a float, got {}", show(w))) }
}

fn block(m: &Mem, w: W) -> Result<W, String> {
    if m.is(w, K_BLOCK) { Ok(w) } else { Err(format!("expected a heap block, got {}", show(w))) }
}

#[inline(always)]
pub fn cell(m: &Mem, p: W, i: W) -> Result<usize, String> {
    let n = mem::size_of(block(m, p)?);
    usize::try_from(int(m, i)?).ok().filter(|&k| k < n).map(|k| k + 1).ok_or_else(|| "block index out of range".into())
}

fn pair(m: &Mem, w: W) -> Result<W, String> {
    if m.is(w, K_PAIR) { Ok(w) } else { Err(format!("expected a pair, got {}", show(w))) }
}

fn bytes_text(m: &Mem, mut w: W) -> Result<Vec<u8>, String> {
    let mut text = Vec::new();
    while m.is(w, K_PAIR) {
        let x = mem::get(w, mem::PAIR_CAR);
        if m.is(x, K_STR) { text.extend_from_slice(mem::str_bytes(x)) } else { text.push(u8::try_from(int(m, x)?).map_err(|_| "symbol byte out of range")?) }
        w = mem::get(w, mem::PAIR_CDR);
    }
    Ok(text)
}

fn sym<'a>(m: &Mem, w: W) -> Result<&'a [u8], String> {
    match w {
        _ if m.is(w, K_STR) => Ok(mem::str_bytes(w)),
        W::TRUE => Ok(b"#t"),
        W::FALSE => Ok(b"#f"),
        _ => Err(format!("expected a symbol, got {}", show(w))),
    }
}

fn kind(m: &Mem, w: W) -> usize {
    if w.is_small() { 0 } else if w.is_float() { 1 } else if w == W::FALSE || w == W::TRUE { 4 } else if !w.is_ptr() { 5 } else {
        match mem::kind_of(w) {
            K_BLOCK => 2,
            K_STR => 4,
            K_CLO => 3,
            K_PAIR => 6,
            _ => if m.int(w).is_some() { 0 } else { 5 },
        }
    }
}

fn hash(m: &Mem, w: W) -> u64 {
    const MASK: u64 = (1 << 47) - 1;
    if let Some(i) = m.int(w) { return mix(i as u64) & MASK }
    if m.is(w, K_STR) {
        let h = mem::get(w, STR_HASH).payload();
        if h != 0 { return h }
        let bytes = mem::str_bytes(w);
        let h = (mix(bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h: u64, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))) & MASK).max(1);
        let ascii = u64::from(bytes.is_ascii());
        // The top byte of the hash word is the string's ASCII fact (qc/kernel/lib/u16.qc str-fact-at).
        mem::set(w, STR_HASH, W(W::uint(h).0 & !(0xff << 56) | ascii << 56));
        return h;
    }
    if w.is_float() { return mix(if w.as_float() == 0.0 { 0 } else { w.0 }) & MASK }
    if w.is_ptr() { mix(m.region_offset(w.payload())) & MASK } else { 0 }
}

fn ascii(m: &Mem, w: W) -> bool { m.is(w, K_STR) && mem::get(w, STR_HASH).0 >> 56 == 1 }
fn ascii_if(w: W, yes: bool) -> W { if yes { mem::set(w, STR_HASH, W(1 << 56)) } w }
fn mix(x: u64) -> u64 {
    let x = (x ^ x >> 33).wrapping_mul(0xff51_afd7_ed55_8ccd);
    let x = (x ^ x >> 33).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ x >> 33
}

fn same(m: &Mem, a: W, b: W) -> bool {
    if a.is_float() && b.is_float() { return a.as_float() == b.as_float() }
    if a == b { return true }
    if m.is(a, K_STR) && m.is(b, K_STR) { return mem::get(a, STR_LEN) == mem::get(b, STR_LEN) && mem::str_bytes(a) == mem::str_bytes(b) }
    matches!((m.int(a), m.int(b)), (Some(x), Some(y)) if x == y)
}
