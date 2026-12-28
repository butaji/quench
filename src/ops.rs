use crate::mem::{self, layout, Fault, K_BLOCK, K_CLO, K_INT64, K_PAIR, K_STR, Mem, STR_HASH, STR_LEN, W};
use crate::kernel::show;

pub type OpFn = fn(&Mem, &[W]) -> Result<W, Fault>;

/// The `N` bytes of a string from an offset, for the wide reads and writes.
fn wide<const N: usize>(m: &Mem, a: &[W]) -> Result<[u8; N], String> {
    usize::try_from(int(m, a[1])?).ok().and_then(|i| sym(m, a[0]).ok()?.get(i..)?.first_chunk().copied()).ok_or_else(|| "string index out of range".to_string())
}
fn put<const N: usize>(m: &Mem, a: &[W], v: [u8; N]) -> Result<W, String> {
    wide::<N>(m, a)?;
    unsafe { mem::slot_ptr(a[0], mem::STR_BYTES).cast::<u8>().add(int(m, a[1])? as usize).cast::<[u8; N]>().write(v) }
    mem::set(a[0], STR_HASH, W::ZERO);
    Ok(a[2])
}

pub const OPS: &[(&str, OpFn)] = &[
    ("%add", |m, a| m.mk_int(int(m, a[0])?.wrapping_add(int(m, a[1])?))),
    ("%sub", |m, a| m.mk_int(int(m, a[0])?.wrapping_sub(int(m, a[1])?))),
    ("%mul", |m, a| m.mk_int(int(m, a[0])?.wrapping_mul(int(m, a[1])?))),
    ("%div", |m, a| m.mk_int(int(m, a[0])?.checked_div(int(m, a[1])?).ok_or_else(|| fault_text(const { layout("F-DIV") }, W::NIL))?)),
    ("%rem", |m, a| m.mk_int(int(m, a[0])?.checked_rem(int(m, a[1])?).ok_or_else(|| fault_text(const { layout("F-DIV") }, W::NIL))?)),
    ("%and", |m, a| m.mk_int(int(m, a[0])? & int(m, a[1])?)),
    ("%or", |m, a| m.mk_int(int(m, a[0])? | int(m, a[1])?)),
    ("%xor", |m, a| m.mk_int(int(m, a[0])? ^ int(m, a[1])?)),
    ("%shl", |m, a| m.mk_int(int(m, a[0])?.wrapping_shl(int(m, a[1])? as u32))),
    ("%shr", |m, a| m.mk_int(int(m, a[0])?.wrapping_shr(int(m, a[1])? as u32))),
    ("%lt", |m, a| Ok(W::bool(int(m, a[0])? < int(m, a[1])?))),
    ("%le", |m, a| Ok(W::bool(int(m, a[0])? <= int(m, a[1])?))),
    ("%eq", |m, a| Ok(W::bool(int(m, a[0])? == int(m, a[1])?))),
    ("%alloc", |m, a| { let n = usize::try_from(int(m, a[0])?).map_err(|_| "negative block size")?; let b = m.alloc(K_BLOCK, n)?; for i in 1..=n { mem::set(b, i, W::ZERO) } Ok(b) }),
    ("%copy", |m, a| { let k = if m.is(a[0], K_STR) { K_STR } else { mem::kind_of(block(m, a[0])?) }; let n = mem::size_of(a[0]); let b = m.alloc(k, n)?; for i in 1..=n { mem::set(b, i, mem::get(a[0], i)) } Ok(b) }),
    ("%grown", |m, a| { let (k, n) = ({ block(m, a[0])?; mem::size_of(a[0]) }, usize::try_from(int(m, a[1])?).map_err(|_| "negative block size")?); let b = m.alloc(K_BLOCK, n)?; for i in 1..=n { mem::set(b, i, if i <= k { mem::get(a[0], i) } else { a[2] }) } Ok(b) }),
    ("%load", |m, a| Ok(mem::get(a[0], cell(m, a[0], a[1])?))),
    ("%store", |m, a| { m.put(a[0], cell(m, a[0], a[1])?, a[2]); Ok(a[2]) }),
    ("%len", |m, a| { block(m, a[0])?; Ok(W::uint(mem::size_of(a[0]) as u64)) }),
    ("%eq?", |m, a| Ok(W::bool(same(m, a[0], a[1])))),
    ("%hash", |m, a| Ok(W::uint(hash(m, a[0])))),
    ("%kind", |m, a| Ok(m.kinds[kind(m, a[0])])),
    ("%symcat", |m, a| m.alloc_cat(sym(m, a[0])?, sym(m, a[1])?).map(|w| ascii_if(w, ascii(m, a[0]) && ascii(m, a[1])))),
    ("%symbytes", |m, a| m.alloc_text(bytes_text(m, a[0])?)),
    ("%symbyte", |m, a| { let i = usize::try_from(int(m, a[1])?).unwrap_or(usize::MAX); Ok(W::small(sym(m, a[0])?.get(i).map_or(-1, |&b| i64::from(b))).unwrap_or(W::ZERO)) }),
    ("%find", |m, a| { let (s, n) = (sym(m, a[0])?, sym(m, a[1])?); let from = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len());
        Ok(W::small(text_at(&s[from..], n).map_or(-1, |at| (from + at) as i64)).unwrap_or(W::ZERO)) }),
    ("%slice", |m, a| { let s = sym(m, a[0])?; let j = usize::try_from(int(m, a[2])?).unwrap_or(0).min(s.len()); let i = usize::try_from(int(m, a[1])?).unwrap_or(0).min(j);
        m.alloc_str(&s[i..j]).map(|w| ascii_if(w, ascii(m, a[0]))) }),
    ("%byte-len", |m, a| Ok(W::uint(sym(m, a[0])?.len() as u64))),
    ("%bytes-new", |m, a| { let n = usize::try_from(int(m, a[0])?).ok().filter(|&n| (n as u64) < mem::HDR_SIZE_MASK).ok_or("bad string size")?; m.alloc_str(&vec![0; n]) }),
    ("%byte-set", |m, a| {
        let i = usize::try_from(int(m, a[1])?).ok().filter(|&i| i < sym(m, a[0]).map_or(0, <[u8]>::len)).ok_or("string index out of range")?;
        unsafe { *mem::slot_ptr(a[0], mem::STR_BYTES).cast::<u8>().add(i) = int(m, a[2])? as u8 }
        mem::set(a[0], STR_HASH, W::ZERO);
        Ok(a[2])
    }),
    ("%get64", |m, a| { let v = wide(m, a)?; m.mk_int(i64::from_le_bytes(v)) }),
    ("%put64", |m, a| { let v = int(m, a[2])?; Ok(put(m, a, v.to_le_bytes())?) }),
    ("%fbits", |m, a| m.mk_int(flt(a[0])?.to_bits() as i64)),
    ("%bitsf", |m, a| Ok(W::float(f64::from_bits(int(m, a[0])? as u64)))),
    ("%fadd", |_, a| Ok(W::float(flt(a[0])? + flt(a[1])?))),
    ("%fsub", |_, a| Ok(W::float(flt(a[0])? - flt(a[1])?))),
    ("%fmul", |_, a| Ok(W::float(flt(a[0])? * flt(a[1])?))),
    ("%fdiv", |_, a| Ok(W::float(flt(a[0])? / flt(a[1])?))),
    ("%car", |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CAR))),
    ("%cdr", |m, a| Ok(mem::get(pair(m, a[0])?, mem::PAIR_CDR))),
    ("%cons", |m, a| { let p = m.alloc(K_PAIR, 2)?; mem::set(p, mem::PAIR_CAR, a[0]); mem::set(p, mem::PAIR_CDR, a[1]); Ok(p) }),
    ("%null?", |_, a| Ok(W::bool(a[0] == W::NIL))),
    ("%sys-read", |m, a| std::fs::read(crate::sys::arg(a, 0)).map_or(Ok(W::NIL), |b| m.alloc_text(b))),
    ("%sys-write", |m, a| std::fs::write(crate::sys::arg(a, 0), crate::sys::bytes(m, a[1])).map_or_else(|e| m.alloc_text(e.to_string().into_bytes()), |()| Ok(W::ZERO))),
    ("%sys-out", |m, a| { use std::io::Write; let b = crate::sys::bytes(m, a[1]); let _ = if int(m, a[0])? == 2 { std::io::stderr().write_all(&b) } else { std::io::stdout().write_all(&b) }; Ok(W::ZERO) }),
    ("%sys-env", |m, a| { use std::os::unix::ffi::OsStrExt; std::env::var_os(std::ffi::OsStr::from_bytes(sym(m, a[0])?)).map_or(Ok(W::NIL), |v| m.alloc_text(v.as_os_str().as_bytes().to_vec())) }),
    ("%exit", |m, a| { let _ = std::io::Write::flush(&mut std::io::stdout()); std::process::exit(int(m, a[0])? as i32) }),
    ("%sys-clock", |m, _| m.mk_int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))),
    ("%sys-args", crate::sys::args),
    ("%sys-call", crate::sys::call),
    ("%sys-show", crate::sys::show),
    ("%sys-parse", crate::sys::parse),
    ("%sys-text", |m, a| if a[0].is_small() { digits(m, a[0].small_of()) } else { m.alloc_text(crate::kernel::show(a[0]).into_bytes()) }),
    ("%peek", |m, a| Ok(W(unsafe { *(addr(m, a[0])? as *const u64) }))),
    ("%word", |m, a| Ok(W::uint(unsafe { *(addr(m, a[0])? as *const W) }.payload()))),
    ("%poke", |m, a| { unsafe { *(addr(m, a[0])? as *mut u64) = a[1].0 } Ok(a[1]) }),
    ("%read", |m, a| { let (n, mut b) = (int(m, a[0])? as usize, [0; 8]); unsafe { std::ptr::copy_nonoverlapping(addr(m, a[1])? as *const u8, b.as_mut_ptr(), n) } m.mk_int(i64::from_le_bytes(b)) }),
    ("%write", |m, a| { let b = int(m, a[2])?.to_le_bytes(); unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), addr(m, a[1])? as *mut u8, int(m, a[0])? as usize) } Ok(a[2]) }),
    ("%fetch", |_, _| Ok(W::ZERO)),
    ("%ptr?", |_, a| Ok(W::bool(a[0].is_ptr()))),
    ("%small?", |_, a| Ok(W::bool(a[0].is_small()))),
    ("%name?", |m, a| Ok(W::bool(kind(m, a[0]) == 4))),
    ("%addr", |_, a| Ok(W::uint(if a[0].is_ptr() { a[0].payload() } else { 0 }))),
    // A program chooses the number in a boxed integer, so a head is an object or nothing.
    ("%head", |_, a| if a[0].is_ptr() { let w = mem::get(a[0], 1); Ok(if w.is_ptr() && mem::kind_of(a[0]) != K_INT64 { w } else { W::NIL }) } else { Err(fault_text(const { layout("F-BLOCK") }, a[0]).into()) }),
    ("%as-block", |m, a| Ok(block(m, a[0])?)),
    ("%sbits", |m, a| m.mk_int(i64::from((flt(a[0])? as f32).to_bits()))),
    ("%single", |m, a| Ok(W::float(f64::from(f32::from_bits(int(m, a[0])? as u32))))),
    ("%get32", |m, a| { let v = wide(m, a)?; m.mk_int(i64::from(u32::from_le_bytes(v))) }),
    ("%put32", |m, a| { let v = int(m, a[2])?; Ok(put(m, a, (v as u32).to_le_bytes())?) }),
    ("%here", |_, _| Ok(W::uint(0))),
    ("%state", |m, _| Ok(W::uint(m.state_addr()))),
    ("%madvise", |_, a| { // semantic layout.qc constants: ADVISE-GIVE(4), ADVISE-LARGE(14), ADVISE-FILL(23)
        let (p, n, adv) = (a[0].payload() as *mut libc::c_void, a[1].payload() as usize, a[2].payload());
        #[cfg(target_os = "linux")]
        unsafe { libc::madvise(p, n, adv as i32); }
        #[cfg(not(target_os = "linux"))]
        if adv == const { layout("ADVISE-GIVE") } && unsafe { libc::madvise(p, n, libc::MADV_FREE) } != 0 { unsafe { libc::madvise(p, n, libc::MADV_DONTNEED); } }
        Ok(W::ZERO)
    }),
    ("%said-int", |_, a| Ok(a[0])),
    ("%said-any", |_, a| Ok(a[0])),
    ("%said-float", |_, a| Ok(a[0])),
    ("%said-bool", |_, a| Ok(a[0])),
    ("%said-name", |_, a| Ok(a[0])),
    ("%name-text", |_, a| Ok(a[0])),
    ("%said-below", |_, a| Ok(a[0])),
];
/// The rows of all ops.
pub const ROWS: &str = include_str!("../qc/kernel/ops.qc");
/// The arity of the op NAME, as qc/kernel/ops.qc states it.
pub fn arity(name: &str) -> Option<usize> {
    let at = ROWS.find(&format!("({} ", own(name)))? + own(name).len() + 2;
    ROWS[at..].split([' ', ')']).next()?.parse().ok()
}
fn own(name: &str) -> &str { match name { "%slot" => "%load", "%slot!" => "%store", _ => name } }

/// The ops the seed does: what its four programs run. Another one is a name without a value.
pub fn find(name: &str) -> Option<usize> { OPS.iter().position(|(n, _)| *n == own(name)) }

fn int(m: &Mem, w: W) -> Result<i64, String> { m.int(w).ok_or_else(|| fault_text(const { layout("F-INT") }, w)) }

// Linux on ARM64 can map the seed above bit 47. An address uses all payload bits.
fn addr(m: &Mem, w: W) -> Result<u64, String> {
    if w.is_small() { Ok(w.payload()) } else { Ok(int(m, w)? as u64) }
}

#[test]
fn address_payload_round_trips() {
    let m = Mem::new();
    for p in [0, 1 << 47, (1 << 48) - 1] {
        assert_eq!(addr(&m, W::uint(p)), Ok(p));
    }
}

fn flt(w: W) -> Result<f64, String> { if w.is_float() { Ok(w.as_float()) } else { Err(fault_text(const { layout("F-FLOAT") }, w)) } }

fn block(m: &Mem, w: W) -> Result<W, String> { if m.is(w, K_BLOCK) { Ok(w) } else { Err(fault_text(const { layout("F-BLOCK") }, w)) } }

#[inline(always)]
pub fn cell(m: &Mem, p: W, i: W) -> Result<usize, String> {
    let n = mem::size_of(block(m, p)?);
    usize::try_from(int(m, i)?).ok().filter(|&k| k < n).map(|k| k + 1).ok_or_else(|| fault_text(const { layout("F-INDEX") }, W::NIL))
}

fn pair(m: &Mem, w: W) -> Result<W, String> { if m.is(w, K_PAIR) { Ok(w) } else { Err(fault_text(const { layout("F-PAIR") }, w)) } }

fn bytes_text(m: &Mem, mut w: W) -> Result<Vec<u8>, String> {
    let mut text = Vec::with_capacity(32);
    for x in crate::kernel::each(&mut w) {
        if m.is(x, K_STR) { text.extend_from_slice(mem::str_bytes(x)) } else { text.push(u8::try_from(int(m, x)?).map_err(|_| "symbol byte out of range")?) }
    }
    Ok(text)
}

fn sym<'a>(m: &Mem, w: W) -> Result<&'a [u8], String> {
    match w { _ if m.is(w, K_STR) => Ok(mem::str_bytes(w)), W::TRUE => Ok(b"#true"), W::FALSE => Ok(b"#false"), _ => Err(format!("expected a symbol, got {}", show(w))) }
}

fn kind(m: &Mem, w: W) -> usize {
    if w.is_small() { 0 } else if w.is_float() { 1 } else if w == W::FALSE || w == W::TRUE { 4 } else if !w.is_ptr() { 5 } else {
        match mem::kind_of(w) { K_BLOCK => 2, K_STR => 4, K_CLO => 3, K_PAIR => 6, _ => if m.int(w).is_some() { 0 } else { 5 } }
    }
}

fn digits(m: &Mem, n: i64) -> Result<W, Fault> {
    let (mut text, mut at, mut left) = ([b'-'; 20], 20, n.unsigned_abs());
    while left > 0 || at == 20 { at -= 1; text[at] = b'0' + (left % 10) as u8; left /= 10 }
    m.alloc_str(&text[at - usize::from(n < 0)..]).map(|w| ascii_if(w, true))
}

pub fn hash(m: &Mem, w: W) -> u64 {
    const MASK: u64 = (1 << 47) - 1;
    if let Some(i) = m.int(w) { return mix(i as u64) & MASK }
    if m.is(w, K_STR) {
        let h = mem::get(w, STR_HASH).payload();
        if h != 0 { return h }
        let bytes = mem::str_bytes(w);
        let h = (mix(bytes.chunks(8).fold(HASH_SEED ^ bytes.len() as u64, text_word)) & MASK).max(1);
        let ascii = u64::from(bytes.is_ascii());
        // The top byte of the hash word is the string's ASCII fact (qc/kernel/lib/u16.qc str-fact-at).
        mem::set(w, STR_HASH, W(W::uint(h).0 & !(0xff << 56) | ascii << 56));
        return h;
    }
    if w.is_float() { return mix(if w.as_float() == 0.0 { 0 } else { w.0 }) & MASK }
    if w.is_ptr() { mix(m.region_offset(w.payload())) & MASK } else { 0 }
}

/// Where `n` starts in `s`: a short text by the machine's search for its rarest byte, a long one by the C library's.
fn text_at(s: &[u8], n: &[u8]) -> Option<usize> {
    let rare = n.iter().position(|b| !b" etaoinsrlduc".contains(b)).unwrap_or(0); let at = |p: *mut libc::c_void| (!p.is_null()).then(|| p as usize - s.as_ptr() as usize);
    if n.is_empty() || n.len() > 16 { return if n.is_empty() { None } else { at(unsafe { libc::memmem(s.as_ptr().cast(), s.len(), n.as_ptr().cast(), n.len()) }) } }
    let next = |i: usize| s.get(i..).and_then(|r| at(unsafe { libc::memchr(r.as_ptr().cast(), n[rare].into(), r.len()) }));
    std::iter::successors(next(rare), |&i| next(i + 1)).map(|i| i - rare).find(|&i| s[i..].starts_with(n))
}

fn ascii(m: &Mem, w: W) -> bool { m.is(w, K_STR) && mem::get(w, STR_HASH).0 >> 56 == 1 }
fn ascii_if(w: W, yes: bool) -> W { if yes { mem::set(w, STR_HASH, W(1 << 56)) } w }
const HASH_SEED: u64 = mem::layout("HASH-SEED");
const HASH_STEP: u64 = mem::layout("HASH-STEP");
/// One step of a text's hash: up to eight bytes, the last ones at the top. The printer's str-hash! (qc/kernel/print-ops.qc) takes the same steps.
fn text_word(h: u64, bytes: &[u8]) -> u64 {
    let w = bytes.iter().rev().fold(0, |w, &b| w << 8 | u64::from(b)) << (64 - 8 * bytes.len());
    let h = (h ^ w).wrapping_mul(HASH_STEP);
    h ^ h >> 32
}
fn mix(x: u64) -> u64 {
    let x = (x ^ x >> 33).wrapping_mul(0xff51_afd7_ed55_8ccd);
    let x = (x ^ x >> 33).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ x >> 33
}

pub fn same(m: &Mem, a: W, b: W) -> bool {
    if a.is_float() && b.is_float() { return a.as_float() == b.as_float() }
    if a == b { return true }
    if m.is(a, K_STR) && m.is(b, K_STR) { return mem::get(a, STR_LEN) == mem::get(b, STR_LEN) && mem::str_bytes(a) == mem::str_bytes(b) }
    matches!((m.int(a), m.int(b)), (Some(x), Some(y)) if x == y)
}

pub fn fault_text(code: u64, w: W) -> String {
    match code & 15 {
        c if c == const { layout("F-INT") } => format!("expected an int, got {}", show(w)),
        c if c == const { layout("F-FLOAT") } => format!("expected a float, got {}", show(w)),
        c if c == const { layout("F-BLOCK") } => format!("expected a heap block, got {}", show(w)),
        c if c == const { layout("F-STRING-INDEX") } => "string index out of range".into(),
        c if c == const { layout("F-INDEX") } => "block index out of range".into(),
        c if c == const { layout("F-DIV") } => "division by zero".into(),
        c if c == const { layout("F-PAIR") } => format!("expected a pair, got {}", show(w)),
        c if c == const { layout("F-FN") } => format!("cannot apply {} to {} operands", show(w), code >> 4),
        c if c == const { layout("F-UNBOUND") } => format!("unbound {}", show(w)),
        c if c == const { layout("F-SPENT") } => "the heap reserve is spent".into(),
        _ => "fault".into(),
    }
}

