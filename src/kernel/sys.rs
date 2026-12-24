use std::cell::RefCell;

use super::mem::{self, Fault, K_PAIR, Mem, W};
use super::{items, show as text, write};

thread_local! {
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static KEPT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub fn set_args(args: Vec<String>) { ARGS.set(args) }

pub fn yes(ok: bool) -> W { if ok { W::TRUE } else { W::FALSE } }

fn slot(m: &Mem, w: W, op: &str) -> Result<usize, Fault> { Ok(m.int(w).ok_or_else(|| format!("{op}: the slot is an int"))? as usize) }

fn kept(slot: usize) -> String { KEPT.with(|k| k.borrow().get(slot).cloned().unwrap_or_default()) }

/// Reads SRC into the heap of M; a form takes at most 6 words per byte of text.
fn heap_read(m: &Mem, src: &[u8], data: bool) -> Result<Vec<W>, Fault> {
    m.reserve((6 * src.len() as u64 + 8) * mem::WORD)?;
    Ok(super::read::read_into(m, true, data, src)?)
}

/// %sys-parse reads straight into the heap.
pub fn parse(m: &Mem, a: &[W]) -> Result<W, Fault> { let forms = heap_read(m, &bytes(m, a[0]), false)?; cons_all(m, forms) }

/// A heap list of XS, in room reserved before.
fn cons_all(m: &Mem, xs: Vec<W>) -> Result<W, Fault> {
    xs.into_iter().rev().try_fold(W::NIL, |d, a| cons(m, a, d))
}

fn cons(m: &Mem, a: W, d: W) -> Result<W, Fault> { let w = m.alloc(K_PAIR, 2)?; mem::set(w, mem::PAIR_CAR, a); mem::set(w, mem::PAIR_CDR, d); Ok(w) }

fn strs(m: &Mem, xs: &[String]) -> Result<W, Fault> {
    m.reserve(xs.iter().map(|x| mem::str_words(x.len()) as u64 + 4).sum::<u64>() * mem::WORD)?;
    xs.iter().rev().try_fold(W::NIL, |rest, x| cons(m, m.alloc_str(x.as_bytes())?, rest))
}

pub fn bytes(m: &Mem, w: W) -> std::borrow::Cow<'static, [u8]> { if m.is(w, mem::K_STR) { mem::str_bytes(w).into() } else { text(w).into_bytes().into() } }

pub fn arg(a: &[W], i: usize) -> String { text(a[i]) }

pub fn list_dir(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let Ok(dir) = std::fs::read_dir(arg(a, 0)) else { return Ok(W::NIL) };
    let mut names: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    strs(m, &names)
}

pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> { ARGS.with_borrow(|a| strs(m, a)) }

pub fn show(m: &Mem, a: &[W]) -> Result<W, Fault> { m.alloc_text(write(a[0]).into_bytes()) }

/// Runs TERM, with each (%sys-kept N) in it replaced by what slot N keeps, on a tier, and keeps the value it gives in SLOT.
pub fn eval(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let slot = slot(m, a[2], "%sys-eval")?;
    let mut term = String::new();
    KEPT.with(|k| super::write_kept(a[1], &k.borrow(), &mut term));
    let data = || { let s = Mem::new(); super::read::read_into(&s, false, true, term.as_bytes()).map(|f| (f.first().map_or_else(Vec::new, |&t| items(t)), s)) };
    let r = match text(a[0]).as_str() {
        "bc" => super::run_source(term.as_bytes(), write),
        "forms" => data().and_then(|(t, _s)| match t[..] { [p, by] => super::native::lower(write(p).as_bytes(), by).map(|t| quoted(&t)), _ => Err("%sys-eval forms: TERM is (PROGRAM BY)".into()) }),
        "image" => data().and_then(|(t, _s)| match t[..] {
            [out, p, world, by] => super::native::image(write(p).as_bytes(), world, by)
                .and_then(|made| [("", made.0), (".map", made.1.into_bytes()), (".links", made.2.into_bytes())].iter().filter(|f| !f.1.is_empty()).try_for_each(|(end, b)| std::fs::write(text(out) + end, b)).map_err(|e| format!("{}: {e}", text(out))))
                .map(|()| "0".to_string()),
            _ => Err("%sys-eval image: TERM is (OUT PROGRAM WORLD BY)".into()),
        }),
        "native" => data().and_then(|(t, _s)| { let argv: Vec<String> = t.into_iter().map(text).collect(); super::native::run_file(&argv.first().cloned().unwrap_or_default(), argv, |w| Ok(write(w))) }),
        t => Err(format!("%sys-eval: no tier {t}")),
    };
    Ok(done(slot, r))
}

fn quoted(e: &str) -> String { super::write_text(e.as_bytes()) }

/// Keeps a result or the text of its error, and says which.
fn done(slot: usize, r: Result<String, String>) -> W { let ok = r.is_ok(); keep(slot, r.unwrap_or_else(|e| quoted(&e))); yes(ok) }

fn keep(slot: usize, v: String) {
    KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() <= slot { k.resize(slot + 1, String::new()) } k[slot] = v })
}

pub fn value(m: &Mem, a: &[W]) -> Result<W, Fault> { Ok(heap_read(m, kept(slot(m, a[0], "%sys-value")?).as_bytes(), true)?.first().copied().unwrap_or(W::NIL)) }

pub fn out(m: &Mem, a: &[W]) -> Result<W, Fault> {
    use std::io::Write;
    let text = if m.is(a[1], mem::K_STR) { mem::str_bytes(a[1]) } else { &bytes(m, a[1]) };
    let _ = if m.int(a[0]) == Some(2) { std::io::stderr().write_all(text) } else { std::io::stdout().write_all(text) };
    Ok(W::ZERO)
}

/// Keeps in SLOT the forms of the files, then the EXTRA forms: one form alone when EXTRA is #f.
pub fn load(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (slot, s) = (slot(m, a[2], "%sys-load")?, Mem::new());
    let read = items(a[0]).into_iter().map(text).map(|p| std::fs::read(&p).map_err(|e| e.to_string()).and_then(|t| super::read(&s, &t)).map_err(|e| format!("{p}: {e}"))).collect::<Result<Vec<_>, String>>();
    let r = read.map(|fs| { let mut forms = fs.concat(); forms.extend(items(a[1])); if a[1] == W::FALSE && forms.len() == 1 { write(forms[0]) } else { format!("({})", forms.into_iter().map(write).collect::<Vec<_>>().join(" ")) } });
    Ok(done(slot, r))
}

pub fn lock(_: &Mem, a: &[W]) -> Result<W, Fault> { Ok(yes(std::fs::File::create(arg(a, 0)).and_then(|f| { f.lock()?; std::mem::forget(f); Ok(()) }).is_ok())) }

pub fn save(m: &Mem, a: &[W]) -> Result<W, Fault> { Ok(yes(std::fs::write(arg(a, 1), kept(slot(m, a[0], "%sys-save")?)).is_ok())) }

/// A word as the kernel takes it: an int, the bytes of a string, (STR . OFFSET) into them, or a list as an array that ends in 0.
fn raw(m: &Mem, w: W, held: &mut Vec<Vec<i64>>) -> i64 {
    if let Some(i) = m.int(w) { return i }
    if m.is(w, mem::K_STR) { return mem::slot_ptr(w, mem::STR_BYTES) as i64 }
    if m.is(w, K_PAIR) && let Some(at) = m.int(mem::get(w, mem::PAIR_CDR)) { return raw(m, mem::get(w, mem::PAIR_CAR), held) + at }
    let words: Vec<i64> = items(w).into_iter().map(|x| raw(m, x, held)).chain([0]).collect();
    held.push(words);
    held[held.len() - 1].as_ptr() as i64
}

/// Call -1 and calls of functions, which only a dynamic program has: its binary sets them, so one library serves both.
pub static FOREIGN: std::sync::OnceLock<unsafe fn(i64, [i64; 10]) -> i64> = std::sync::OnceLock::new();

/// Finds the function a name stands for (call -1), or calls the one at the address N.
///
/// # Safety
/// N is -1 and V[0] a C string, or N is the address of a C function that takes V.
pub unsafe fn foreign(n: i64, v: [i64; 10]) -> i64 {
    let [p, q, r, s, t, u, w, x, y, z] = v;
    if n == -1 { return unsafe { libc::dlsym(libc::RTLD_DEFAULT, p as *const libc::c_char) as i64 } }
    unsafe { std::mem::transmute::<usize, extern "C" fn(i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) -> i64>(n as usize)(p, q, r, s, t, u, w, x, y, z) }
}

/// The system call A[0] (what it gives, or -errno), or the C function at the address A[0]. Call -2 starts the program A[1] = (FILE ARGV), found on the path, and gives its number. Call -1 gives the address of the function a name stands for, 0 for none: only a dynamic program has any.
pub fn call(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (mut held, mut v, n) = (Vec::new(), [0i64; 10], m.int(a[0]).ok_or("%sys-call: the number is an int")?);
    for (to, w) in v.iter_mut().zip(items(a[1])) { *to = raw(m, w, &mut held) }
    let [p, q, r, s, t, u, ..] = v;
    m.mk_int(match n {
        -2 => unsafe { start(p as *const libc::c_char, q as *const *mut libc::c_char) },
        -1 | 4096.. if let Some(f) = FOREIGN.get() => unsafe { f(n, v) },
        _ => match unsafe { libc::syscall(n as libc::c_long, p, q, r, s, t, u) } { -1 => -i64::from(std::io::Error::last_os_error().raw_os_error().unwrap_or(0)), r => r },
    })
}

/// A program Rust starts ignores a closed pipe, and one it starts would inherit that.
unsafe fn start(file: *const libc::c_char, argv: *const *mut libc::c_char) -> i64 {
    unsafe extern "C" { static environ: *const *mut libc::c_char; }
    let mut pid = 0;
    let e = unsafe {
        let was = libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        let e = libc::posix_spawnp(&mut pid, file, std::ptr::null(), std::ptr::null(), argv, environ);
        libc::signal(libc::SIGPIPE, was);
        e
    };
    i64::from(if e == 0 { pid } else { -e })
}
