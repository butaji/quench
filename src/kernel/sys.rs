//! The kernel's system calls, the only effects a KQ program has besides `%write` and `%exit`: read and
//! write a file, list a directory, the clock, the host's arguments, parse text into data, and run
//! processes. `%sys-run` runs a list of commands on all cores at once, each under a time limit, and keeps
//! the results here; `%sys-result` reads them one field at a time. An op that allocates can be retried
//! after a refill, so each one here is a pure read of its inputs until it allocates, and `%sys-run`, the
//! one that acts, allocates nothing.

use std::cell::RefCell;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::mem::{self, Fault, K_PAIR, Mem, W};
use super::{Value, lift, text};

/// One finished command: its exit status (-1 killed at the limit, -2 not started), wall ms, stdout, stderr.
/// A job's status, wall time in µs, stdout, stderr and peak RSS in KB.
struct Ran(i64, i64, String, String, i64);

thread_local! {
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static RAN: RefCell<Vec<Ran>> = const { RefCell::new(Vec::new()) };
}

/// Sets what `%sys-args` returns on this thread.
pub fn set_args(args: &[String]) {
    ARGS.with(|a| *a.borrow_mut() = args.to_vec());
}

/// `v` in the heap: what the op returns. The whole value's bytes are asked for first, so a refill comes
/// before the first allocation (a retried op starts over: refilling per object would never finish on a
/// value larger than one hole, and no collection runs while the parts are unrooted).
fn build(m: &Mem, v: &Value) -> Result<W, Fault> {
    m.reserve(words(v) * mem::WORD)?;
    place(m, v)
}

/// The heap words `v` takes, headers included.
fn words(v: &Value) -> u64 {
    match v {
        Value::Int(_) => 2,
        Value::Sym(s) => mem::str_words(s.len()) as u64 + 1,
        Value::Pair(p) => 3 + words(&p.0) + words(&p.1),
        _ => 0,
    }
}

fn place(m: &Mem, v: &Value) -> Result<W, Fault> {
    match v {
        Value::Int(i) => m.mk_int(*i),
        Value::Float(f) => Ok(W::float(*f)),
        Value::Sym(s) if &***s == "#t" => Ok(W::TRUE),
        Value::Sym(s) if &***s == "#f" => Ok(W::FALSE),
        Value::Sym(s) => m.alloc_str(s.as_bytes()),
        Value::Nil | Value::Obj(_) => Ok(W::NIL),
        Value::Pair(p) => {
            let (a, d) = (place(m, &p.0)?, place(m, &p.1)?);
            let w = m.alloc(K_PAIR, 2)?;
            mem::set(w, mem::PAIR_CAR, a);
            mem::set(w, mem::PAIR_CDR, d);
            Ok(w)
        }
    }
}

fn sym(s: &str) -> Value {
    Value::Sym(std::rc::Rc::new(s.to_owned()))
}

fn list(xs: impl DoubleEndedIterator<Item = Value>) -> Value {
    xs.rev().fold(Value::Nil, |tail, x| Value::Pair(std::rc::Rc::new((x, tail))))
}

fn items(v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = v;
    while let Value::Pair(p) = rest {
        out.push(p.0.clone());
        rest = &p.1;
    }
    out
}

fn arg(a: &[W], i: usize) -> String {
    text(&lift(a[i]))
}

/// `(%sys-read PATH)`: the file's text, or `()` when it cannot be read.
pub fn read(m: &Mem, a: &[W]) -> Result<W, Fault> {
    std::fs::read(arg(a, 0)).map_or(Ok(W::NIL), |b| m.alloc_str(&b))
}

/// `(%sys-write PATH TEXT)`: writes the file whole; 0, or the error's text.
pub fn write(m: &Mem, a: &[W]) -> Result<W, Fault> {
    std::fs::write(arg(a, 0), arg(a, 1)).map_or_else(|e| m.alloc_str(e.to_string().as_bytes()), |()| Ok(W::ZERO))
}

/// `(%sys-list DIR)`: the directory's entry names in byte order, or `()` when it cannot be read.
pub fn list_dir(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let Ok(dir) = std::fs::read_dir(arg(a, 0)) else { return Ok(W::NIL) };
    let mut names: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    build(m, &list(names.iter().map(|n| sym(n))))
}

/// `(%sys-clock)`: milliseconds since the Unix epoch.
pub fn clock(m: &Mem, _: &[W]) -> Result<W, Fault> {
    m.mk_int(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))
}

/// `(%sys-args)`: the host's arguments, as strings.
pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> {
    let v = ARGS.with(|a| list(a.borrow().iter().map(|s| sym(s))));
    build(m, &v)
}

/// `(%sys-parse TEXT)`: the text's forms as quoted data, a list (the reader's format check is the only check).
pub fn parse(m: &Mem, a: &[W]) -> Result<W, Fault> {
    build(m, &super::forms(&arg(a, 0))?)
}

/// `(%sys-show V)`: `v` written so that `%sys-parse` reads it back.
pub fn show(m: &Mem, a: &[W]) -> Result<W, Fault> {
    m.alloc_str(super::write(&lift(a[0])).as_bytes())
}

fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = r.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    })
}

fn run_one(argv: &[String], limit: Duration) -> Ran {
    let start = Instant::now();
    // A job whose first word ends in / runs in that directory.
    let (dir, argv) = match argv.split_first() {
        Some((d, rest)) if d.ends_with('/') => (Some(d.as_str()), rest),
        _ => (None, argv),
    };
    let Some((exe, rest)) = argv.split_first() else { return Ran(-2, 0, String::new(), "empty command".into(), 0) };
    let mut cmd = Command::new(exe);
    if let Some(d) = dir {
        cmd.current_dir(d);
    }
    let child = cmd.args(rest).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Ran(-2, 0, String::new(), format!("{exe}: {e}"), 0),
    };
    let (out, err) = (child.stdout.take().map(drain), child.stderr.take().map(drain));
    let pid = child.id() as libc::pid_t;
    let (status, rss) = loop {
        let (mut st, mut ru) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
        // SAFETY: wait4 on our own child, with pointers to locals.
        match unsafe { libc::wait4(pid, &mut st, libc::WNOHANG, &mut ru) } {
            0 if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                break (-1, 0);
            }
            0 => std::thread::sleep(Duration::from_millis(1)),
            p if p == pid => break (if libc::WIFEXITED(st) { i64::from(libc::WEXITSTATUS(st)) } else { -1 }, ru.ru_maxrss),
            _ => break (-1, 0),
        }
    };
    let text = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    let us = start.elapsed().as_micros() as i64;
    Ran(status, us, text(out), text(err), rss)
}

/// `(%sys-run JOBS LIMIT-MS)`: runs each job (a list: the program, then its arguments; a first word
/// ending in / is the directory it runs in; an int before it, a shorter limit for that job) on all cores, each
/// killed after LIMIT-MS; the number of jobs. Their results replace the previous run's.
pub fn run(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let ms = |n: i64| Duration::from_millis(n.max(0) as u64);
    let limit = ms(m.int(a[1]).ok_or("%sys-run: the limit is an int")?);
    let jobs: Vec<(Duration, Vec<String>)> = items(&lift(a[0]))
        .iter()
        .map(|j| match items(j).split_first() {
            Some((Value::Int(n), rest)) => (ms(*n).min(limit), rest.iter().map(text).collect()),
            _ => (limit, items(j).iter().map(text).collect()),
        })
        .collect();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, usize::from).min(jobs.len().max(1));
    let mut ran: Vec<(usize, Ran)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(j) = jobs.get(i) else { break };
                        out.push((i, run_one(&j.1, j.0)));
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    ran.sort_by_key(|(i, _)| *i);
    let n = ran.len();
    RAN.with(|r| *r.borrow_mut() = ran.into_iter().map(|(_, r)| r).collect());
    m.mk_int(n as i64)
}

/// `(%sys-result I FIELD)`: field 0 (status), 1 (ms), 2 (stdout), 3 (stderr), 4 (peak RSS, KB) or 5 (µs)
/// of job I of the last run.
pub fn result(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (i, f) = (m.int(a[0]).ok_or("job index")? as usize, m.int(a[1]).ok_or("field")?);
    let v = RAN.with(|r| r.borrow().get(i).map(|Ran(st, us, o, e, rss)| match f { 0 => Value::Int(*st), 1 => Value::Int(us / 1000), 2 => sym(o), 3 => sym(e), 4 => Value::Int(*rss), _ => Value::Int(*us) }));
    build(m, &v.ok_or("no such job")?)
}

/// `(%sys-pack OUT SEED PROGRAMS)`: writes the quench binary OUT, the executable SEED with PROGRAMS, a
/// list of (EXT FILE) naming each extension's machine-code image, appended (`image::pack`); 0, or the error's text.
pub fn pack(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let programs: Vec<(String, String)> = items(&lift(a[2])).iter().map(|p| { let kv = items(p); (text(&kv[0]), text(&kv[1])) }).collect();
    super::image::pack(&arg(a, 0), &arg(a, 1), &programs).map_or_else(|e| m.alloc_str(e.as_bytes()), |()| Ok(W::ZERO))
}
