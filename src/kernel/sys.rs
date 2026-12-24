use std::cell::RefCell;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::mem::{self, Fault, K_PAIR, Mem, W};
use super::{int, items, show as text, write};

struct Ran(i64, i64, String, String, i64);

thread_local! {
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static RAN: RefCell<Vec<Ran>> = const { RefCell::new(Vec::new()) };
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
    xs.into_iter().rev().try_fold(W::NIL, |d, a| { let w = m.alloc(K_PAIR, 2)?; mem::set(w, mem::PAIR_CAR, a); mem::set(w, mem::PAIR_CDR, d); Ok(w) })
}

fn strs(m: &Mem, xs: &[String]) -> Result<W, Fault> {
    m.reserve(xs.iter().map(|x| mem::str_words(x.len()) as u64 + 4).sum::<u64>() * mem::WORD)?;
    let xs = xs.iter().map(|x| m.alloc_str(x.as_bytes())).collect::<Result<Vec<W>, Fault>>()?;
    cons_all(m, xs)
}

pub fn bytes(m: &Mem, w: W) -> std::borrow::Cow<'static, [u8]> { if m.is(w, mem::K_STR) { mem::str_bytes(w).into() } else { text(w).into_bytes().into() } }

pub fn arg(a: &[W], i: usize) -> String { text(a[i]) }

pub fn list_dir(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let Ok(dir) = std::fs::read_dir(arg(a, 0)) else { return Ok(W::NIL) };
    let mut names: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    strs(m, &names)
}

/// N bytes of a file from AT on, or from -AT before its end.
pub fn read_part(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (at, n) = (m.int(a[1]).ok_or("%sys-read-part: a place")?, m.int(a[2]).and_then(|n| usize::try_from(n).ok()).ok_or("%sys-read-part: a length")?);
    let part = super::image::Span::whole(&arg(a, 0)).and_then(|s| s.read((at + if at < 0 { s.len as i64 } else { 0 }) as usize, n).map_err(|e| e.to_string()));
    part.map_or(Ok(W::NIL), |b| m.alloc_str(&b))
}

pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> { ARGS.with_borrow(|a| strs(m, a)) }

pub fn show(m: &Mem, a: &[W]) -> Result<W, Fault> { m.alloc_str(write(a[0]).as_bytes()) }

fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || { let mut b = Vec::new(); let _ = r.read_to_end(&mut b); String::from_utf8_lossy(&b).into_owned() })
}

/// Runs ARGV (in the folder its first word names, when that ends with /) for at most LIMIT.
fn run_one(argv: &[String], limit: Duration) -> Ran {
    let start = Instant::now();
    let (dir, argv) = match argv.split_first() { Some((d, rest)) if d.ends_with('/') => (Some(d.as_str()), rest), _ => (None, argv) };
    let Some((exe, rest)) = argv.split_first() else { return Ran(-2, 0, String::new(), "empty command".into(), 0) };
    let mut cmd = Command::new(exe);
    if let Some(d) = dir { cmd.current_dir(d); }
    let mut child = match cmd.args(rest).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return Ran(-2, 0, String::new(), format!("{exe}: {e}"), 0),
    };
    let (out, err) = (child.stdout.take().map(drain), child.stderr.take().map(drain));
    let pid = child.id() as libc::pid_t;
    let (status, rss) = loop {
        let (mut st, mut ru) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
        match unsafe { libc::wait4(pid, &mut st, libc::WNOHANG, &mut ru) } {
            0 if start.elapsed() > limit => { let _ = child.kill(); let _ = child.wait(); break (-1, 0) }
            0 => std::thread::sleep(Duration::from_millis(1)),
            p if p == pid => break (if libc::WIFEXITED(st) { i64::from(libc::WEXITSTATUS(st)) } else { -1 }, ru.ru_maxrss),
            _ => break (-1, 0),
        }
    };
    let text = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    Ran(status, start.elapsed().as_micros() as i64, text(out), text(err), rss)
}

/// Runs the jobs, each ([MS] WORD...), on as many threads as there are cores, and keeps what they gave for %sys-result.
pub fn run(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let ms = |n: i64| Duration::from_millis(n.max(0) as u64);
    let limit = ms(m.int(a[1]).ok_or("%sys-run: the limit is an int")?);
    let jobs: Vec<(Duration, Vec<String>)> = items(a[0]).into_iter().map(|j| match items(j).split_first() {
        Some((&n, rest)) if let Some(n) = int(n) => (ms(n).min(limit), rest.iter().map(|&x| text(x)).collect()),
        _ => (limit, items(j).into_iter().map(text).collect()),
    }).collect();
    let next = AtomicUsize::new(0);
    let work = || std::iter::from_fn(|| { let i = next.fetch_add(1, Ordering::Relaxed); jobs.get(i).map(|j| (i, run_one(&j.1, j.0))) }).collect::<Vec<_>>();
    let mut ran: Vec<(usize, Ran)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..std::thread::available_parallelism().map_or(1, usize::from).min(jobs.len().max(1))).map(|_| s.spawn(work)).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    ran.sort_by_key(|(i, _)| *i);
    let n = ran.len();
    RAN.with(|r| *r.borrow_mut() = ran.into_iter().map(|(_, r)| r).collect());
    m.mk_int(n as i64)
}

pub fn result(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (i, f) = (m.int(a[0]).ok_or("job index")? as usize, m.int(a[1]).ok_or("field")?);
    let v = RAN.with(|r| r.borrow().get(i).map(|Ran(st, us, o, e, rss)| match f { 0 => Ok(*st), 1 => Ok(us / 1000), 2 => Err(o.clone()), 3 => Err(e.clone()), 4 => Ok(*rss), _ => Ok(*us) }));
    v.ok_or("no such job")?.map_or_else(|t| m.alloc_str(t.as_bytes()), |n| m.mk_int(n))
}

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
    keep(slot, r.as_ref().map_or_else(|e| quoted(e), String::clone));
    Ok(yes(r.is_ok()))
}

fn quoted(e: &str) -> String { super::write_text(e.as_bytes()) }

fn keep(slot: usize, v: String) {
    KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() <= slot { k.resize(slot + 1, String::new()) } k[slot] = v })
}

pub fn value(m: &Mem, a: &[W]) -> Result<W, Fault> { Ok(heap_read(m, kept(slot(m, a[0], "%sys-value")?).as_bytes(), true)?.first().copied().unwrap_or(W::NIL)) }

/// Keeps in a slot the next text that a program asks this compiler with, if there is one.
pub fn asked(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (mut from, mut n, mut b) = (std::io::stdin().lock(), [0; 8], Vec::new());
    let whole = from.read_exact(&mut n).is_ok() && { b.resize(usize::from_le_bytes(n), 0); from.read_exact(&mut b).is_ok() };
    keep(slot(m, a[0], "%sys-asked")?, String::from_utf8(b).unwrap_or_default());
    Ok(yes(whole))
}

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
    keep(slot, r.as_ref().map_or_else(|e| quoted(e), String::clone));
    Ok(yes(r.is_ok()))
}

static LOCKS: std::sync::Mutex<Vec<(String, std::fs::File)>> = std::sync::Mutex::new(Vec::new());
/// Waits until no other process holds the file; it is held until `unlock` or the end of the process.
pub fn lock(_: &Mem, a: &[W]) -> Result<W, Fault> { Ok(yes(std::fs::File::create(arg(a, 0)).and_then(|f| { f.lock()?; LOCKS.lock().unwrap().push((arg(a, 0).to_string(), f)); Ok(()) }).is_ok())) }
pub fn unlock(_: &Mem, a: &[W]) -> Result<W, Fault> { let (mut ls, name) = (LOCKS.lock().unwrap(), arg(a, 0).to_string()); let n = ls.len(); ls.retain(|l| l.0 != name); Ok(yes(ls.len() < n)) }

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

/// The system call A[0] with at most 6 arguments: what it gives, or -errno.
pub fn call(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (mut held, mut v) = (Vec::new(), [0i64; 6]);
    for (to, w) in v.iter_mut().zip(items(a[1])) { *to = raw(m, w, &mut held) }
    let r = unsafe { libc::syscall(m.int(a[0]).ok_or("%sys-call: the number is an int")? as _, v[0], v[1], v[2], v[3], v[4], v[5]) };
    m.mk_int(if r == -1 { -i64::from(std::io::Error::last_os_error().raw_os_error().unwrap_or(0)) } else { r as i64 })
}
