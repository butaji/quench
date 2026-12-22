
use std::cell::RefCell;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::mem::{self, Fault, K_PAIR, Mem, W};
use super::{Value, lift, text};

struct Ran(i64, i64, String, String, i64);

thread_local! {
    static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static RAN: RefCell<Vec<Ran>> = const { RefCell::new(Vec::new()) };
    static KEPT: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

pub fn set_args(args: &[String]) {
    ARGS.with(|a| *a.borrow_mut() = args.to_vec());
}

fn build(m: &Mem, v: &Value) -> Result<W, Fault> {
    m.reserve(words(v) * mem::WORD)?;
    place(m, v)
}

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

pub fn read(m: &Mem, a: &[W]) -> Result<W, Fault> {
    std::fs::read(arg(a, 0)).map_or(Ok(W::NIL), |b| m.alloc_str(&b))
}

pub fn write(m: &Mem, a: &[W]) -> Result<W, Fault> {
    std::fs::write(arg(a, 0), arg(a, 1)).map_or_else(|e| m.alloc_str(e.to_string().as_bytes()), |()| Ok(W::ZERO))
}

pub fn list_dir(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let Ok(dir) = std::fs::read_dir(arg(a, 0)) else { return Ok(W::NIL) };
    let mut names: Vec<String> = dir.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    build(m, &list(names.iter().map(|n| sym(n))))
}

pub fn clock(m: &Mem, _: &[W]) -> Result<W, Fault> {
    m.mk_int(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))
}

pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> {
    let v = ARGS.with(|a| list(a.borrow().iter().map(|s| sym(s))));
    build(m, &v)
}

pub fn parse(m: &Mem, a: &[W]) -> Result<W, Fault> {
    build(m, &super::forms(&arg(a, 0))?)
}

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

pub fn result(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (i, f) = (m.int(a[0]).ok_or("job index")? as usize, m.int(a[1]).ok_or("field")?);
    let v = RAN.with(|r| r.borrow().get(i).map(|Ran(st, us, o, e, rss)| match f { 0 => Value::Int(*st), 1 => Value::Int(us / 1000), 2 => sym(o), 3 => sym(e), 4 => Value::Int(*rss), _ => Value::Int(*us) }));
    build(m, &v.ok_or("no such job")?)
}

pub fn pack(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let programs: Vec<(String, String)> = items(&lift(a[2])).iter().map(|p| { let kv = items(p); (text(&kv[0]), text(&kv[1])) }).collect();
    super::image::pack(&arg(a, 0), &arg(a, 1), &programs).map_or_else(|e| m.alloc_str(e.as_bytes()), |()| Ok(W::ZERO))
}

pub fn eval(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let slot = m.int(a[2]).ok_or("%sys-eval: the slot is an int")? as usize;
    let term = KEPT.with(|k| kept_in(&lift(a[1]), &k.borrow()));
    let r = match text(&lift(a[0])).as_str() {
        "bc" => super::run_source(super::write(&term).as_bytes()),
        "clif" => super::native::run(super::write(&term).as_bytes()),
        "forms" => super::native::lower(super::write(&term).as_bytes()).map(|t| sym(&t)),
        "image" => match items(&term).as_slice() {
            [out, p] => super::native::image(super::write(p).as_bytes())
                .and_then(|(b, map)| std::fs::write(text(out), b).and_then(|()| std::fs::write(format!("{}.map", text(out)), map)).map_err(|e| format!("{}: {e}", text(out))))
                .map(|()| Value::Int(0)),
            _ => Err("%sys-eval image: TERM is (OUT PROGRAM)".into()),
        },
        "native" => {
            let argv: Vec<String> = items(&term).iter().map(text).collect();
            let image = argv.first().cloned().unwrap_or_default();
            std::fs::read(&image).map_err(|e| format!("{image}: {e}")).and_then(|b| super::native::run_image(b, argv))
        }
        t => Err(format!("%sys-eval: no tier {t}")),
    };
    let ok = r.is_ok();
    keep(slot, r.unwrap_or_else(|e| sym(&e)));
    Ok(if ok { W::TRUE } else { W::FALSE })
}

fn keep(slot: usize, v: Value) {
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() <= slot { k.resize(slot + 1, Value::Nil) }
        k[slot] = v;
    })
}

fn kept_in(v: &Value, slots: &[Value]) -> Value {
    let (mut items, mut rest) = (Vec::new(), v);
    while let Value::Pair(p) = rest {
        if let (Value::Sym(h), Value::Pair(r)) = (&p.0, &p.1) && &***h == "%sys-kept" && let Value::Int(n) = r.0 {
            if items.is_empty() { return slots.get(n as usize).map_or(Value::Nil, |k| kept_in(k, slots)) }
        }
        items.push(kept_in(&p.0, slots));
        rest = &p.1;
    }
    items.into_iter().rev().fold(rest.clone(), |tail, x| Value::Pair(std::rc::Rc::new((x, tail))))
}

pub fn count(m: &Mem, a: &[W]) -> Result<W, Fault> {
    if a[0] == W::TRUE {
        super::count_start(m.int(a[1]).map_or(u64::MAX, |n| n as u64));
    } else {
        let counts = super::count_stop();
        let slot = m.int(a[1]).ok_or("%sys-count: the slot is an int")? as usize;
        keep(slot, list(counts.into_iter().map(|(n, i, e)| list([Value::Sym(n), Value::Int(i as i64), Value::Int(e as i64)].into_iter()))));
    }
    Ok(W::ZERO)
}

pub fn value(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let slot = m.int(a[0]).ok_or("%sys-value: the slot is an int")? as usize;
    let v = KEPT.with(|k| k.borrow().get(slot).cloned().unwrap_or(Value::Nil));
    build(m, &v)
}

pub fn show_text(m: &Mem, a: &[W]) -> Result<W, Fault> {
    m.alloc_str(text(&lift(a[0])).as_bytes())
}

pub fn set_args_op(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let v: Vec<String> = items(&lift(a[0])).iter().map(text).collect();
    set_args(&v);
    let _ = m;
    Ok(W::ZERO)
}

pub fn cd(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let _ = m;
    Ok(if std::env::set_current_dir(arg(a, 0)).is_ok() { W::TRUE } else { W::FALSE })
}

pub fn out(m: &Mem, a: &[W]) -> Result<W, Fault> {
    use std::io::Write;
    let t = arg(a, 1);
    let _ = if m.int(a[0]) == Some(2) { std::io::stderr().write_all(t.as_bytes()) } else { std::io::stdout().write_all(t.as_bytes()) };
    Ok(W::ZERO)
}

pub fn load(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let slot = m.int(a[2]).ok_or("%sys-load: the slot is an int")? as usize;
    let mut forms = Vec::new();
    let mut failed = None;
    for p in items(&lift(a[0])) {
        let p = text(&p);
        match std::fs::read(&p).map_err(|e| format!("{p}: {e}")).and_then(|t| super::read(&t).map_err(|e| format!("{p}: {e}"))) {
            Ok(fs) => forms.extend(fs),
            Err(e) => { failed = Some(e); break }
        }
    }
    let one = a[1] == W::FALSE;
    forms.extend(items(&lift(a[1])));
    let ok = failed.is_none();
    keep(slot, failed.map_or_else(|| if one && forms.len() == 1 { forms.remove(0) } else { list(forms.into_iter()) }, |e| sym(&e)));
    Ok(if ok { W::TRUE } else { W::FALSE })
}

pub fn mtime(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let t = std::fs::metadata(arg(a, 0)).and_then(|md| md.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(-1, |d| d.as_millis() as i64);
    m.mk_int(t)
}

pub fn lock(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let _ = m;
    let ok = std::fs::File::create(arg(a, 0)).and_then(|f| { f.lock()?; std::mem::forget(f); Ok(()) }).is_ok();
    Ok(if ok { W::TRUE } else { W::FALSE })
}

pub fn rename(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let _ = m;
    Ok(if std::fs::rename(arg(a, 0), arg(a, 1)).is_ok() { W::TRUE } else { W::FALSE })
}

pub fn allocated(m: &Mem, _: &[W]) -> Result<W, Fault> {
    m.mk_int(super::allocated_words() as i64)
}

pub fn save(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let slot = m.int(a[0]).ok_or("%sys-save: the slot is an int")? as usize;
    let text = KEPT.with(|k| k.borrow().get(slot).map(super::write).unwrap_or_default());
    Ok(if std::fs::write(arg(a, 1), text).is_ok() { W::TRUE } else { W::FALSE })
}

pub fn remove(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let _ = m;
    Ok(if std::fs::remove_file(arg(a, 0)).is_ok() { W::TRUE } else { W::FALSE })
}
