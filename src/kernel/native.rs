//! A KQ program as machine code: `qc/kernel/clif.qc` (run on the kernel) lowers its term, the heap
//! prelude included, to machine forms; `clif::print` makes the code; `main` runs it in a `Mem` of its
//! own, the same words and collector (qc/kernel/heap.qc, itself compiled here) the bytecode VM uses.
//! The host functions the code calls (`kq_*`) are the edge: faults, ints past 48 bits, and every op
//! the lowering leaves to the interpreter's op table.

use std::cell::Cell;

use super::mem::{Fault, Mem, W};
use super::{LAYOUT, Value, lift, show_w};
use crate::clif::{code, print};

thread_local! {
    /// The run's memory.
    static MEM: Cell<*const Mem> = const { Cell::new(std::ptr::null()) };
    /// The address of the unit's static table, and the op table's index of each entry that names an op.
    static TABLE: Cell<u64> = const { Cell::new(0) };
    static OPS: std::cell::RefCell<Vec<Option<usize>>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The unit's `kq.apply1`: calls a closure with one argument (the refill closure, from Rust).
    static APPLY1: Cell<usize> = const { Cell::new(0) };
}

fn mem() -> &'static Mem {
    // SAFETY: `run` sets the run's `Mem` before the code runs and keeps it until it returns.
    unsafe { &*MEM.get() }
}

/// A fault in machine code ends the process: its outcome, as the interpreter shows one, on stdout.
fn die(msg: &str) -> ! {
    use std::io::Write;
    print!("error: {msg}");
    let _ = std::io::stdout().flush();
    std::process::exit(1)
}

/// A fault (clif.qc's F-* codes) as the interpreter words it, about the word `w`.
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
    retry(|m| m.mk_int(i)).0
}

/// Entry `i` of the unit's static table.
fn datum(i: u64) -> W {
    super::mem::get(W::ptr(TABLE.get()), i as usize + 1)
}

/// A heap object of `bytes` (its header included) once the bump range is spent; its address.
extern "C" fn kq_alloc(bytes: u64) -> u64 {
    retry(|m| m.alloc(super::mem::K_BLOCK, bytes as usize / 8 - 1)).payload()
}

/// Runs `f` on the run's memory, refilling the heap (the collector, in machine code) when it asks.
fn retry(f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop {
        match f(mem()) {
            Ok(w) => return w,
            Err(Fault::Error(e)) => die(&e),
            Err(Fault::Refill(bytes)) => {
                let refill = mem().st(super::mem::S_REFILL);
                // SAFETY: `kq.apply1` of this unit: (closure, argument) -> value, system convention.
                let apply: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(APPLY1.get()) };
                apply(refill.0, W::uint(bytes).0);
                if mem().st(super::mem::S_IN_REFILL).payload() != 0 {
                    die(&fault_text(9, W::NIL));
                }
            }
        }
    }
}

/// An op of the interpreter's table (`ops::OPS`) on words, as the bytecode VM runs it: the ops the
/// lowering does not print inline run here, so every op has the interpreter's meaning.
fn op(name: u64, args: &[u64]) -> u64 {
    let i = OPS.with(|o| o.borrow()[name as usize]).unwrap_or_else(|| die(&format!("unknown op {}", show_w(datum(name)))));
    let f = super::ops::OPS[i].2;
    // SAFETY: W is a transparent u64.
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

/// The host functions the code calls, by name.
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

/// The layout's bindings as surface constants, `(define (NAME) VALUE)` each (clif.qc reads them so).
fn layout_defines() -> Result<String, String> {
    let mut out = String::new();
    for bind in super::read::read_all(LAYOUT.as_bytes())? {
        let Value::Pair(p) = &bind else { return Err(format!("layout: {}", super::write(&bind))) };
        let Value::Pair(v) = &p.1 else { return Err(format!("layout: {}", super::write(&bind))) };
        out.push_str(&format!("(define ({}) {})\n", super::write(&p.0), super::write(&v.0)));
    }
    Ok(out)
}

const SURFACE: &str = include_str!("../../qc/kernel/surface.qc");
const CLIF: &str = include_str!("../../qc/kernel/clif.qc");

/// The lowering, expanded: clif.qc's term (a KQ fn of a program's datum and the state's address).
fn lowering() -> Result<String, String> {
    let expansion = format!("(let ((expand {SURFACE}\n)) (expand (quote ({}\n{CLIF}\n))))", layout_defines()?);
    Ok(super::show(&super::run_source(expansion.as_bytes())?))
}

/// The lowering's answer for a program: its static table's entries, the closed fns among them (by
/// index), and the unit.
struct Lowered { data: Vec<Value>, codes: Vec<(usize, String)>, unit: Value }

/// The machine forms of the program `src` (one KQ expression) with the heap prelude around it, for
/// the state block at `state` and the static table at `table`.
fn lower_for(src: &[u8], state: u64, table: u64) -> Result<Lowered, String> {
    let whole = whole_program(src)?;
    let out = match lowerer()? {
        Some(image) => lower_native(&image, &whole, state, table)?,
        None => super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table}))", lowering()?).as_bytes())?,
    };
    decode(&out)
}

/// The program `src` inside the heap prelude, written as data. Read as code first: a string reads as
/// (quote STRING), which stays a literal inside the datum.
fn whole_program(src: &[u8]) -> Result<String, String> {
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    let whole = super::prelude().iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)"));
    let code = super::read::read_all(whole.as_bytes())?;
    let [whole] = code.as_slice() else { return Err("a program is one expression".into()) };
    Ok(super::write(whole))
}

/// The lowering as machine code: the image of a program that lowers the term written in the file its
/// first argument names, for the state and table its next two give, and writes the answer to the file
/// its fourth names. It is made once per lowering text (by the lowering on bytecode) and kept beside
/// this executable under the text's hash; None while it is being made.
fn lowerer() -> Result<Option<std::path::PathBuf>, String> {
    thread_local! { static MAKING: Cell<bool> = const { Cell::new(false) }; }
    if MAKING.get() {
        return Ok(None);
    }
    let text = lowering()?;
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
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
        std::fs::write(&tmp, made?).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())?;
    }
    Ok(Some(path))
}

/// The lowering's answer for the written program `whole`, from the lowerer image run in a process of its own
/// (an image runs at fixed addresses, so one process holds one).
fn lower_native(image: &std::path::Path, whole: &str, state: u64, table: u64) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!("qx-lower-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (input, output) = (dir.join("in.kq"), dir.join("out.kq"));
    std::fs::write(&input, whole).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let run = std::process::Command::new(exe)
        .arg("kq-native").arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output)
        .output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    let _ = std::fs::remove_dir_all(&dir);
    let text = text.map_err(|_| format!("clif: the lowerer failed: {}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
    // the answer is written quoted, so it reads back as data (a text as its symbol)
    match super::read::read_all(&text)?.pop() {
        Some(Value::Pair(q)) => list(&q.1).pop().ok_or_else(|| "clif: the lowerer wrote nothing".into()),
        _ => Err("clif: the lowerer wrote nothing".into()),
    }
}

/// The lowering's answer `out` taken apart.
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
    // clif.qc hands each finished function over as its text, so the forms it has made are no work for its collector
    let funcs = list(unit).into_iter().map(|f| match f {
        Value::Sym(text) => super::read::read_all(text.as_bytes())?.pop().ok_or_else(|| "clif: an empty function".to_string()),
        f => Ok(f),
    });
    let unit = funcs.rev().try_fold(Value::Nil, |tail, f| Ok::<_, String>(Value::Pair(std::rc::Rc::new((f?, tail)))))?;
    Ok(Lowered { data: list(data), codes, unit })
}

/// The items of the list `v`.
fn list(v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = v;
    while let Value::Pair(p) = rest {
        out.push(p.0.clone());
        rest = &p.1;
    }
    out
}

/// The machine forms of `src` (for `qx kq-forms`).
pub fn lower(src: &[u8]) -> Result<String, String> {
    let m = Mem::new();
    Ok(super::write(&lower_for(src, m.state_addr(), m.static_next())?.unit))
}

/// Where an image's code and its literals (the state block first) are mapped: fixed, so the code
/// holds their addresses as constants and the image runs wherever it is loaded.
const CODE_BASE: u64 = 0x5000_0000_0000;
const STATICS_BASE: u64 = 0x5800_0000_0000;
/// An image: this magic, then u64 LE words: the static table's address, the code's and the literals'
/// byte counts, the count of op names; each op name (its u64 length and bytes, empty for an entry that
/// names no op); the code (`clif::image`, entries main and kq.apply1); the literals (`Mem::statics_bytes`).
const MAGIC: &[u8; 8] = b"QKNATIV1";
const ENTRIES: usize = 2;

/// The program's static table, at `at` (the first literal after the lowering), with its entries.
fn literals(m: &mut Mem, low: &Lowered, at: u64) -> W {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    assert_eq!(table.payload(), at, "the static table is the first literal after the lowering");
    for (i, v) in low.data.iter().enumerate() {
        let w = super::lower(m, v);
        super::mem::set(table, i + 1, w);
    }
    table
}

/// The machine-code image of the program `src`, for `run_image` (`qx kq-image FILE OUT`).
pub fn image(src: &[u8]) -> Result<Vec<u8>, String> {
    lowerer()?; // made before this image's memory takes the fixed addresses it needs too
    let mut m = Mem::at(STATICS_BASE);
    let at = m.static_next();
    let low = lower_for(src, m.state_addr(), at)?;
    let table = literals(&mut m, &low, at);
    let mut b = crate::block::Blocks::default();
    let form = b.of_value(&low.unit);
    let mut closures = Vec::new();
    let code = crate::clif::image::emit(CODE_BASE as usize, ENTRIES, |arena| {
        let mut module = code::Unit::new(print::isa()?, shims());
        let printed = print::print(&b, form, &mut module)?;
        let id = |name: &str| printed.iter().find(|(n, _)| n == name).map(|f| f.1).ok_or_else(|| format!("clif: no {name}"));
        let entries = [id("main")?, id("kq.apply1")?];
        let codes = low.codes.iter().map(|(i, n)| Ok((*i, id(n)?))).collect::<Result<Vec<_>, String>>()?;
        let linked = module.link(arena)?;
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
    Ok(out)
}

/// The run's memory and its final word, handed from the thread that ran the code.
struct Done(Mem, u64);
// SAFETY: the memory is the process's mappings; the thread that used it has ended.
unsafe impl Send for Done {}

/// The stack the code runs on: machine frames stand where the VM's frame stack holds its frames, so it
/// is reserved as large (pages are touched only as deep as the program goes).
const STACK_BYTES: usize = 1 << 32;

/// Runs the program `src` as machine code; its value.
pub fn run(src: &[u8]) -> Result<Value, String> {
    run_image(image(src)?, Vec::new())
}

/// Runs a machine-code image (`image`) with `args` as `%sys-args`; the program's value.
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

/// The image's parts: (table address, op names, code, literals).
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
    // SAFETY: the image was just mapped at CODE_BASE, readable, writable and executable.
    let entries = unsafe { crate::clif::image::link_shims(CODE_BASE as usize, ENTRIES, |n| shims.iter().find(|s| s.0 == n).map(|s| s.1)) }?;
    TABLE.set(table);
    OPS.with(|o| *o.borrow_mut() = names.iter().map(|n| super::ops::find(n)).collect());
    APPLY1.set(CODE_BASE as usize + entries[1]);
    MEM.set(&m);
    // SAFETY: entry 0 is the unit's `main`, of the system convention, `() -> word`; the image stays
    // mapped for the process's life, and `m` outlives the call.
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(CODE_BASE as usize + entries[0]) };
    let w = main();
    MEM.set(std::ptr::null());
    Ok(Done(m, w))
}
