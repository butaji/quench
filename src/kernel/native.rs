
use std::cell::Cell;

use super::mem::{Fault, Mem, W};
use super::{LAYOUT, Value, lift, show_w, source};
use crate::clif::{code, print};

thread_local! {
    static MEM: Cell<*const Mem> = const { Cell::new(std::ptr::null()) };
    static TABLE: Cell<u64> = const { Cell::new(0) };
    static OPS: std::cell::RefCell<Vec<Option<usize>>> = const { std::cell::RefCell::new(Vec::new()) };
    static APPLY1: Cell<usize> = const { Cell::new(0) };
}

fn mem() -> &'static Mem {
    unsafe { &*MEM.get() }
}

fn die(msg: &str) -> ! {
    use std::io::Write;
    print!("error: {msg}");
    let _ = std::io::stdout().flush();
    std::process::exit(1)
}

fn fault_text(code: u64, w: W) -> String {
    match code & 15 {
        1 => format!("expected an int, got {}", show_w(w)),
        2 => format!("expected a float, got {}", show_w(w)),
        3 => format!("expected a heap block, got {}", show_w(w)),
        4 => "block index out of range".into(),
        5 => "division by zero".into(),
        6 => format!("expected a pair, got {}", show_w(w)),
        7 => format!("cannot apply {} to {} operands", show_w(w), code >> 4),
        8 => format!("unbound {}", show_w(datum(w.0))),
        9 => "the heap reserve is spent".into(),
        _ => "fault".into(),
    }
}

extern "C" fn kq_fault(code: u64, w: u64) {
    die(&fault_text(code, W(w)))
}

extern "C" fn kq_unbox64(w: u64) -> i64 {
    mem().int(W(w)).unwrap_or_else(|| die(&fault_text(1, W(w))))
}

extern "C" fn kq_box64(i: i64) -> u64 {
    mem().set_st(super::mem::S_QUIET, W::uint(1));
    let w = retry(|m| m.mk_int(i)).0;
    mem().set_st(super::mem::S_QUIET, W::uint(0));
    w
}

fn datum(i: u64) -> W {
    super::mem::get(W::ptr(TABLE.get()), i as usize + 1)
}

extern "C" fn kq_alloc(bytes: u64) -> u64 {
    retry(|m| m.alloc(super::mem::K_BLOCK, bytes as usize / 8 - 1)).payload()
}

fn retry(f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop {
        match f(mem()) {
            Ok(w) => return w,
            Err(Fault::Error(e)) => die(&e),
            Err(Fault::Refill(bytes)) => {
                let refill = mem().st(super::mem::S_REFILL);
                let apply: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(APPLY1.get()) };
                apply(refill.0, W::uint(bytes).0);
                if mem().st(super::mem::S_IN_REFILL).payload() != 0 {
                    die(&fault_text(9, W::NIL));
                }
            }
        }
    }
}

fn op(name: u64, args: &[u64]) -> u64 {
    let i = OPS.with(|o| o.borrow()[name as usize]).unwrap_or_else(|| die(&format!("unknown op {}", show_w(datum(name)))));
    let f = super::ops::OPS[i].2;
    let args: &[W] = unsafe { std::slice::from_raw_parts(args.as_ptr().cast(), args.len()) };
    retry(|m| f(m, args)).0
}

extern "C" fn kq_op0(name: u64) -> u64 {
    op(name, &[])
}

extern "C" fn kq_op1(name: u64, a: u64) -> u64 {
    op(name, &[a])
}

extern "C" fn kq_op2(name: u64, a: u64, b: u64) -> u64 {
    op(name, &[a, b])
}

extern "C" fn kq_op3(name: u64, a: u64, b: u64, c: u64) -> u64 {
    op(name, &[a, b, c])
}

fn shims() -> Vec<(String, usize)> {
    let fns: &[(&str, usize)] = &[
        ("kq_fault", kq_fault as *const () as usize),
        ("kq_unbox64", kq_unbox64 as *const () as usize),
        ("kq_box64", kq_box64 as *const () as usize),
        ("kq_alloc", kq_alloc as *const () as usize),
        ("kq_op0", kq_op0 as *const () as usize),
        ("kq_op1", kq_op1 as *const () as usize),
        ("kq_op2", kq_op2 as *const () as usize),
        ("kq_op3", kq_op3 as *const () as usize),
    ];
    fns.iter().map(|&(n, a)| (n.to_string(), a)).collect()
}

fn layout_defines() -> Result<String, String> {
    let mut out = String::new();
    for bind in super::read::read_all(LAYOUT.as_bytes())? {
        let Value::Pair(p) = &bind else { return Err(format!("layout: {}", super::write(&bind))) };
        let Value::Pair(v) = &p.1 else { return Err(format!("layout: {}", super::write(&bind))) };
        out.push_str(&format!("(define ({}) {})\n", super::write(&p.0), super::write(&v.0)));
    }
    Ok(out)
}

fn lowering() -> Result<String, String> {
    let expansion = format!("(let ((expand {}\n)) (expand (quote ({}\n{}\n))))", source("qc/kernel/surface.qc")?, layout_defines()?, source("qc/kernel/clif.qc")?);
    Ok(super::show(&super::run_source(expansion.as_bytes())?))
}

struct Lowered { data: Vec<Value>, codes: Vec<(usize, String)>, unit: Value }

fn lower_for(src: &[u8], state: u64, table: u64) -> Result<Lowered, String> {
    let whole = whole_program(src)?;
    let out = match lowerer()? {
        Some(image) => lower_native(&image, &whole, state, table)?,
        None => super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table}))", lowering()?).as_bytes())?,
    };
    decode(&out)
}

fn whole_program(src: &[u8]) -> Result<String, String> {
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    let whole = super::prelude()?.iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)"));
    let code = super::read::read_all(whole.as_bytes())?;
    let [whole] = code.as_slice() else { return Err("a program is one expression".into()) };
    Ok(super::write(whole))
}

fn lowerer() -> Result<Option<std::path::PathBuf>, String> {
    thread_local! { static MAKING: Cell<bool> = const { Cell::new(false) }; }
    if MAKING.get() { return Ok(None) }
    let text = lowering()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let key = std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), (&text, std::fs::metadata(&exe).and_then(|m| m.modified()).ok()));
    let path = exe.with_file_name(format!("qx-lower.{key:016x}.img"));
    if !path.exists() {
        let arg = |i: usize| format!("(%car {})", (0..i).fold("(%cdr (%sys-args))".to_string(), |a, _| format!("(%cdr {a})")));
        let program = format!(
            "(let ((lower {text})) (%sys-write {} (%sys-show (%cons (quote quote) (%cons (lower (%car (%sys-parse (%sys-read {}))) (%car (%sys-parse {})) (%car (%sys-parse {}))) (quote ()))))))",
            arg(3), arg(0), arg(1), arg(2)
        );
        MAKING.set(true);
        let made = image(program.as_bytes());
        MAKING.set(false);
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let (bytes, map) = made?; std::fs::write(&tmp, bytes).and_then(|()| std::fs::write(path.with_extension("img.map"), map)).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())?;
    }
    Ok(Some(path))
}

fn lower_native(image: &std::path::Path, whole: &str, state: u64, table: u64) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!("qx-lower-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (input, output) = (dir.join("in.qc"), dir.join("out.qc"));
    std::fs::write(&input, whole).map_err(|e| e.to_string())?;
    let quench = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("quench");
    let run = std::process::Command::new(quench)
        .arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output)
        .output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    let _ = std::fs::remove_dir_all(&dir);
    let text = text.map_err(|_| format!("clif: the lowerer failed ({}): {}{}", run.status, String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
    match super::read::read_all(&text)?.pop() {
        Some(Value::Pair(q)) => list(&q.1).pop().ok_or_else(|| "clif: the lowerer wrote nothing".into()),
        _ => Err("clif: the lowerer wrote nothing".into()),
    }
}

fn decode(out: &Value) -> Result<Lowered, String> {
    let parts = list(out);
    if let Some(Value::Sym(s)) = parts.first() && s.as_str() == "clif-error" {
        return Err(format!("clif: {}", super::show(out)));
    }
    let [data, codes, unit] = parts.as_slice() else { return Err(format!("clif: {}", super::show(out))) };
    let codes = list(codes).iter().map(|c| match c {
        Value::Pair(p) => match (&p.0, list(&p.1).as_slice()) { (Value::Int(i), [n]) => Ok((*i as usize, super::text(n))), _ => Err("clif: a code entry".to_string()) },
        _ => Err("clif: a code entry".to_string()),
    }).collect::<Result<_, _>>()?;
    let funcs = list(unit).into_iter().map(|f| match f {
        Value::Sym(text) => super::read::read_all(text.as_bytes())?.pop().ok_or_else(|| "clif: an empty function".to_string()),
        f => Ok(f),
    });
    let unit = funcs.rev().try_fold(Value::Nil, |tail, f| Ok::<_, String>(Value::Pair(std::rc::Rc::new((f?, tail)))))?;
    Ok(Lowered { data: list(data), codes, unit })
}

fn list(v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = v;
    while let Value::Pair(p) = rest {
        out.push(p.0.clone());
        rest = &p.1;
    }
    out
}

pub fn lower(src: &[u8]) -> Result<String, String> {
    let m = Mem::new();
    Ok(super::write(&lower_for(src, m.state_addr(), m.static_next())?.unit))
}

const CODE_BASE: u64 = 0x5000_0000_0000;
const STATICS_BASE: u64 = 0x5800_0000_0000;
const MAGIC: &[u8; 8] = b"QKNATIV1";
const ENTRIES: usize = 2;

fn literals(m: &mut Mem, low: &Lowered, at: u64) -> W {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    assert_eq!(table.payload(), at, "the static table is the first literal after the lowering");
    for (i, v) in low.data.iter().enumerate() {
        let w = super::lower(m, v);
        super::mem::set(table, i + 1, w);
    }
    table
}

pub fn image(src: &[u8]) -> Result<(Vec<u8>, String), String> {
    lowerer()?;
    let mut m = Mem::at(STATICS_BASE);
    let at = m.static_next();
    let low = lower_for(src, m.state_addr(), at)?;
    let table = literals(&mut m, &low, at);
    let mut b = crate::block::Blocks::default();
    let form = b.of_value(&low.unit);
    let mut closures = Vec::new();
    let mut map = String::new();
    let code = crate::clif::image::emit(CODE_BASE as usize, ENTRIES, |arena| {
        let mut module = code::Unit::new(print::isa()?, shims());
        let printed = print::print(&b, form, &mut module)?;
        let id = |name: &str| printed.iter().find(|(n, _)| n == name).map(|f| f.1).ok_or_else(|| format!("clif: no {name}"));
        let entries = [id("main")?, id("kq.apply1")?];
        let codes = low.codes.iter().map(|(i, n)| Ok((*i, id(n)?))).collect::<Result<Vec<_>, String>>()?;
        let linked = module.link(arena)?;
        map = printed.iter().map(|(n, f)| format!("{:x} {n}\n", linked.addr(*f)) + &linked.runs[*f as usize].iter().map(|&(at, op)| format!("{at:x} {n} {}\n", linked.ops[op as usize])).collect::<String>()).collect();
        closures = codes.into_iter().map(|(i, f)| (i, linked.addr(f))).collect();
        Ok((entries.iter().map(|&f| linked.addr(f)).collect(), linked.shims))
    })?;
    for (i, addr) in closures {
        let clo = m.alloc_static(super::mem::K_CLO, 1);
        super::mem::set(clo, super::mem::CLO_CODE, W::uint(addr as u64));
        super::mem::set(table, i + 1, clo);
    }
    let names: Vec<String> = low.data.iter().map(|v| super::text(v)).map(|t| if super::ops::find(&t).is_some() { t } else { String::new() }).collect();
    let statics = m.statics_bytes();
    let mut out = MAGIC.to_vec();
    for n in [at, code.len() as u64, statics.len() as u64, names.len() as u64] {
        out.extend(n.to_le_bytes());
    }
    for n in &names {
        out.extend((n.len() as u64).to_le_bytes());
        out.extend(n.as_bytes());
    }
    out.extend(code);
    out.extend(statics);
    Ok((out, map))
}

struct Done(Mem, u64);
unsafe impl Send for Done {}

const STACK_BYTES: usize = 1 << 32;

pub fn run(src: &[u8]) -> Result<Value, String> {
    run_image(image(src)?.0, Vec::new())
}

pub fn run_image(bytes: Vec<u8>, args: Vec<String>) -> Result<Value, String> {
    let run = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(move || {
            super::sys::set_args(&args);
            run_here(&bytes)
        })
        .map_err(|e| e.to_string())?;
    let Done(m, w) = run.join().map_err(|_| "clif: the run panicked".to_string())??;
    let v = lift(W(w));
    drop(m);
    Ok(v)
}

fn parts(b: &[u8]) -> Result<(u64, Vec<String>, &[u8], &[u8]), String> {
    let bad = || "not a native image".to_string();
    let word = |at: usize| b.get(at..at + 8).map(|w| u64::from_le_bytes(w.try_into().expect("8 bytes"))).ok_or_else(bad);
    if b.get(..MAGIC.len()) != Some(MAGIC) {
        return Err(bad());
    }
    let (table, code_len, statics_len, n) = (word(8)?, word(16)? as usize, word(24)? as usize, word(32)?);
    let mut at = 40;
    let mut names = Vec::new();
    for _ in 0..n {
        let len = word(at)? as usize;
        names.push(String::from_utf8_lossy(b.get(at + 8..at + 8 + len).ok_or_else(bad)?).into_owned());
        at += 8 + len;
    }
    let code = b.get(at..at + code_len).ok_or_else(bad)?;
    let statics = b.get(at + code_len..at + code_len + statics_len).ok_or_else(bad)?;
    Ok((table, names, code, statics))
}

fn run_here(bytes: &[u8]) -> Result<Done, String> {
    let (table, names, code, statics) = parts(bytes)?;
    let mut m = Mem::at(STATICS_BASE);
    m.load_statics(statics);
    crate::clif::image::map_image(CODE_BASE as usize, code)?;
    let shims = shims();
    let entries = unsafe { crate::clif::image::link_shims(CODE_BASE as usize, ENTRIES, |n| shims.iter().find(|s| s.0 == n).map(|s| s.1)) }?;
    TABLE.set(table);
    OPS.with(|o| *o.borrow_mut() = names.iter().map(|n| n.starts_with('%').then(|| super::ops::find(n)).flatten()).collect());
    APPLY1.set(CODE_BASE as usize + entries[1]);
    MEM.set(&m);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(CODE_BASE as usize + entries[0]) };
    let w = main();
    MEM.set(std::ptr::null());
    Ok(Done(m, w))
}
