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
    /// The unit's data by index: the static word of each, and the op table's index when it names an op.
    static DATA: std::cell::RefCell<Vec<(W, Option<usize>)>> = const { std::cell::RefCell::new(Vec::new()) };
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
    DATA.with(|d| d.borrow()[i as usize].0)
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
    let i = DATA.with(|d| d.borrow()[name as usize].1).unwrap_or_else(|| die(&format!("unknown op {}", show_w(datum(name)))));
    let f = super::ops::OPS[i].2;
    let args: Vec<W> = args.iter().map(|&w| W(w)).collect();
    retry(|m| f(m, &args)).0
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
    // Read as code first: a string reads as (quote STRING), which stays a literal inside the datum.
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    let whole = super::prelude().iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)"));
    let code = super::read::read_all(whole.as_bytes())?;
    let [whole] = code.as_slice() else { return Err("a program is one expression".into()) };
    let whole = super::write(whole);
    let call = format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table}))", lowering()?);
    let out = super::run_source(call.as_bytes())?;
    let parts = list(&out);
    if let Some(Value::Sym(s)) = parts.first() && s.as_str() == "clif-error" {
        return Err(format!("clif: {}", super::show(&out)));
    }
    let [data, codes, unit] = parts.as_slice() else { return Err(format!("clif: {}", super::show(&out))) };
    let codes = list(codes).iter().map(|c| match c {
        Value::Pair(p) => match (&p.0, &p.1) { (Value::Int(i), n) => Ok((*i as usize, super::text(n))), _ => Err("clif: a code entry".to_string()) },
        _ => Err("clif: a code entry".to_string()),
    }).collect::<Result<_, _>>()?;
    Ok(Lowered { data: list(data), codes, unit: unit.clone() })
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

/// The run's memory and its final word, handed from the thread that ran the code.
struct Done(Mem, u64);
// SAFETY: the memory is the process's mappings; the thread that used it has ended.
unsafe impl Send for Done {}

/// The stack the code runs on: machine frames stand where the VM's frame stack holds its frames, so it
/// is reserved as large (pages are touched only as deep as the program goes).
const STACK_BYTES: usize = 1 << 32;

/// Runs the program `src` as machine code; its value.
pub fn run(src: &[u8]) -> Result<Value, String> {
    let src = src.to_vec();
    let run = std::thread::Builder::new().stack_size(STACK_BYTES).spawn(move || run_here(&src)).map_err(|e| e.to_string())?;
    let Done(m, w) = run.join().map_err(|_| "clif: the run panicked".to_string())??;
    let v = lift(W(w));
    drop(m);
    Ok(v)
}

fn run_here(src: &[u8]) -> Result<Done, String> {
    use super::mem::{CLO_CODE, K_BLOCK, K_CLO, set};
    let mut m = Mem::new();
    let at = m.static_next();
    let low = lower_for(src, m.state_addr(), at)?;
    let table = m.alloc_static(K_BLOCK, low.data.len());
    assert_eq!(table.payload(), at, "the static table is the first static object");
    let data: Vec<(W, Option<usize>)> = low.data.iter().map(|v| (super::lower(&mut m, v), super::ops::find(&super::text(v)))).collect();
    for (i, d) in data.iter().enumerate() {
        set(table, i + 1, d.0);
    }
    let mut b = crate::block::Blocks::default();
    let form = b.of_value(&low.unit);
    let mut module = code::Unit::new(print::isa()?, shims());
    let printed = print::print(&b, form, &mut module)?;
    let id = |name: &str| printed.funcs.iter().find(|(n, _)| n == name).map(|f| f.1).ok_or_else(|| format!("clif: no {name}"));
    let (main, apply1) = (id("main")?, id("kq.apply1")?);
    let codes = low.codes.iter().map(|(i, n)| Ok((*i, id(n)?))).collect::<Result<Vec<_>, String>>()?;
    let linked = module.link(&mut code::global())?;
    for (i, f) in codes {
        let clo = m.alloc_static(K_CLO, 1);
        set(clo, CLO_CODE, W::uint(linked.addr(f) as u64));
        set(table, i + 1, clo);
    }
    DATA.with(|d| *d.borrow_mut() = data);
    APPLY1.set(linked.addr(apply1));
    MEM.set(&m);
    // SAFETY: `main` is the unit's entry of the system convention, `() -> word`, sealed executable;
    // the code stays in the arena for the process's life, and `m` outlives the call.
    let entry: extern "C" fn() -> u64 = unsafe { std::mem::transmute(linked.addr(main)) };
    std::mem::forget(linked);
    let w = entry();
    MEM.set(std::ptr::null());
    Ok(Done(m, w))
}
