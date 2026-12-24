use std::cell::RefCell;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::mem::{self, Fault, K_PAIR, Mem, W};
use crate::kernel::{int, items, show as text, write};

struct Ran(i64, i64, String, String, i64);

thread_local! {
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static RAN: RefCell<Vec<Ran>> = const { RefCell::new(Vec::new()) };
}

pub fn set_args(args: Vec<String>) { ARGS.set(args) }

pub fn yes(ok: bool) -> W { if ok { W::TRUE } else { W::FALSE } }

/// Reads SRC into the heap of M; a form takes at most 6 words per byte of text.
fn heap_read(m: &Mem, src: &[u8]) -> Result<Vec<W>, Fault> {
    m.reserve((6 * src.len() as u64 + 8) * mem::WORD)?;
    Ok(crate::read::read_into(m, true, src)?)
}

/// %sys-parse reads straight into the heap.
pub fn parse(m: &Mem, a: &[W]) -> Result<W, Fault> { let forms = heap_read(m, &bytes(m, a[0]))?; cons_all(m, forms) }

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

pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> { ARGS.with_borrow(|a| strs(m, a)) }

pub fn show(m: &Mem, a: &[W]) -> Result<W, Fault> { m.alloc_text(write(a[0]).into_bytes()) }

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
    RAN.with(|r| *r.borrow_mut() = ran.into_iter().map(|(_, r)| r).collect());
    m.mk_int(jobs.len() as i64)
}

pub fn result(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (i, f) = (m.int(a[0]).ok_or("job index")? as usize, m.int(a[1]).ok_or("field")?);
    let v = RAN.with(|r| r.borrow().get(i).map(|Ran(st, us, o, e, rss)| match f { 0 => Ok(*st), 1 => Ok(us / 1000), 2 => Err(o.clone()), 3 => Err(e.clone()), 4 => Ok(*rss), _ => Ok(*us) }));
    v.ok_or("no such job")?.map_or_else(|t| m.alloc_text(t.into_bytes()), |n| m.mk_int(n))
}
