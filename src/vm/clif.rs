//! Dev-time handler override (feature `clif`): the op handlers `crate::clif` compiled from the Blocks
//! on disk replace the release ones, every op and every variant, so a chain that enters compiled
//! code stays in it: cells hold the compiled handlers themselves, which dispatch to each other in
//! Cranelift's tail convention. One entry gate of a few instructions moves `execute`'s arguments
//! (`vm`, `pc`, `base` in r12, r13, r14 for `rust-preserve-none`) into that convention.

use std::sync::OnceLock;

use crate::block::{Atom, Ref};
use crate::clif::{Field, Host, HostShim, Layout, Program};

use super::Vm;
use super::code::{A_BYTE, B_HALF, C_HALF, HEAD, SITE, SITE_WORDS, words};
use super::frame::Ci;
use super::ops::{shims, specialized};
use super::run::Status;
use super::site::Fact;
use super::wire::{Shape, Shim};
use crate::op::{COUNT, NAMES, Op};
use crate::value::Value;

/// A symbol resolver: a symbol's address in the loaded binary, if it has one.
type Resolver<'a> = Option<&'a dyn Fn(&str) -> Option<usize>>;

/// The compiled handler of each op (by opcode), then of each variant (at `COUNT + slot(op, fact)`;
/// 0 where the op has none).
static BODIES: OnceLock<Vec<usize>> = OnceLock::new();

fn slot(op: Op, fact: Fact) -> usize {
    op as usize * Fact::ALL.len() + fact as usize
}

/// The handler table from the compiled handlers in `handlers()`'s order.
fn table(compiled: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut t = vec![0; COUNT * (1 + Fact::ALL.len())];
    let slots = (0..COUNT).chain(variants().into_iter().map(|(op, f)| COUNT + slot(op, f)));
    slots.zip(compiled).for_each(|(i, w)| t[i] = w);
    t
}

/// The cross-platform `(enter_fn, stub_addr)` trampolines compiled by Cranelift (zero inline asm).
static TRAMPOLINES: OnceLock<(EnterFn, usize)> = OnceLock::new();

pub type EnterFn = extern "C" fn(&mut Vm, *const u64, *mut Value) -> Status;

fn trampolines() -> &'static (EnterFn, usize) {
    TRAMPOLINES.get_or_init(|| {
        let (enter, stub) = crate::clif::trampolines(ql_stub_translate as *const () as usize).expect("clif trampolines");
        // SAFETY: `enter` is `ql_enter_c`, compiled with the C ABI `(I64, I64, I64) -> I8`.
        let enter_fn: EnterFn = unsafe { std::mem::transmute::<usize, EnterFn>(enter) };
        (enter_fn, stub)
    })
}

/// The C side of `ql_stub_c`.
extern "C" fn ql_stub_translate(vm: &mut Vm, pc: *const u64) -> *const u64 {
    // SAFETY: `ql_stub_c` runs only as a stub cell's handler, for the call being made.
    unsafe { super::fun::translated(vm, pc) }
}

/// The handler word of a function's stub cell: `ql_stub_c` once compiled handlers run, else `release`.
pub fn stub_word(release: usize) -> usize {
    if BODIES.get().is_some() { trampolines().1 } else { release }
}

/// The compiled entry trampoline once compiled handlers are installed.
pub fn enter_fn() -> Option<EnterFn> {
    BODIES.get().map(|_| trampolines().0)
}

/// Every (op, fact) with a variant handler, in a fixed order.
fn variants() -> Vec<(Op, Fact)> {
    let ops = (0..COUNT).filter_map(|i| Op::from_u8(i as u8));
    ops.flat_map(|op| Fact::ALL.into_iter().filter(move |&f| specialized(op, f).is_some()).map(move |f| (op, f))).collect()
}

/// The handler word of `op`'s cell: the compiled one, else `release`.
pub fn handler_word(op: usize, release: usize) -> usize {
    BODIES.get().map_or(release, |b| b[op])
}

/// The handler word of `op`'s variant for `fact`: the compiled one, else `release`.
pub fn variant_word(op: Op, fact: Fact, release: usize) -> usize {
    BODIES.get().map_or(release, |b| b[COUNT + slot(op, fact)])
}

fn field(offset: usize, bytes: u8) -> Field {
    Field { offset: offset as i32, bytes }
}

/// Each handler's name (`Op` or `Op:Fact`) and its cell's words: the ops, then the variants.
fn handlers() -> Vec<(String, usize)> {
    let ops = (0..COUNT).map(|i| (NAMES[i].to_string(), words(Op::from_u8(i as u8).expect("an op"))));
    ops.chain(variants().into_iter().map(|(op, f)| (format!("{}:{f:?}", NAMES[op as usize]), words(op)))).collect()
}

/// The host's description for the printer. With a `resolve` over a binary's symbols (the
/// bootstrap's), the shims are the addresses it has them at; without, this process's.
fn host(resolve: Resolver<'_>) -> Result<Host, String> {
    let at = |symbol: &str, here: usize| match resolve {
        None => Ok(here),
        Some(r) => r(symbol).ok_or_else(|| format!("the binary has no symbol {symbol}")),
    };
    let shims = shims::table().into_iter().map(|s: Shim| Ok(HostShim { name: s.name, addr: at(s.symbol, s.addr)?, nargs: s.nargs, coded: s.shape == Shape::Coded })).collect::<Result<Vec<_>, String>>()?;
    let half = size_of::<u16>();
    Ok(Host {
        handlers: handlers(),
        shims,
        consts: shims::consts(),
        layout: Layout {
            head: HEAD,
            site: SITE,
            site_words: SITE_WORDS,
            a: field(A_BYTE, 1),
            b: field(B_HALF * half, half as u8),
            c: field(C_HALF * half, half as u8),
            vm_ci: std::mem::offset_of!(Vm, ci) as i32,
            ci_pc: std::mem::offset_of!(Ci, pc) as i32,
        },
        done: Status::Done as i64,
        error: Status::Error as i64,
    })
}

/// Compiles the Blocks in `sources` and installs their handlers: every op and variant, or none.
/// Call before the first `Vm::new`: cells translated earlier keep the handlers they got. Returns
/// the number of handlers.
pub fn install(sources: &[Vec<u8>]) -> Result<usize, String> {
    let image = crate::clif::compile(&host(None)?, &unfolded(sources)?)?;
    let n = image.bodies.len();
    BODIES.set(table(image.bodies.iter().copied())).map_err(|_| "handlers already installed")?;
    std::mem::forget(image);
    Ok(n)
}

/// The code image of the Blocks in `sources` for the address `base` (`crate::clif::emit`), calling the
/// shims at the addresses `resolve` finds in the binary the image will run in.
pub fn emit(sources: &[Vec<u8>], base: usize, resolve: Resolver<'_>) -> Result<Vec<u8>, String> {
    crate::clif::emit(&host(resolve)?, &unfolded(sources)?, base)
}

/// Installs the handlers of the image mapped at `base`. Call before the first `Vm::new`.
///
/// # Safety
/// `base` holds an image `emit` made for it, mapped executable.
pub unsafe fn adopt(base: usize) -> Result<usize, String> {
    let n = handlers().len();
    // SAFETY: the caller maps an image at `base`.
    let offsets = unsafe { crate::clif::image_offsets(base, n)? };
    BODIES.set(table(offsets.into_iter().map(|at| base + at))).map_err(|_| "handlers already installed")?;
    Ok(n)
}

pub use crate::qc::algebra::UNFOLD;

/// The program of `sources` with each op's prim uses unfolded into their bodies.
fn unfolded(sources: &[Vec<u8>]) -> Result<Program, String> {
    let mut prog = crate::clif::read(sources)?;
    let mut vm = Vm::new();
    crate::qc::primitives::register(&mut vm);
    crate::qc::mix::load_source(&mut vm, &crate::qc::algebra::source(UNFOLD)?, UNFOLD)?;
    let mut forms = Vec::new();
    for src in sources {
        let text = std::str::from_utf8(src).map_err(|e| e.to_string())?;
        let d = crate::qc::mix::data(&mut vm, text)?;
        forms.extend(vm.items(d));
    }
    let forms = crate::qc::mix::list(&mut vm, &forms);
    let defs = crate::qc::mix::call(&mut vm, "defs-of", &[forms]).map_err(|e| format!("unfold: the definitions: {e}"))?;
    vm.registry.push(defs);
    for i in 0..prog.ops.len() {
        let b = to_value(&mut vm, &prog, prog.ops[i].1);
        let r = crate::qc::mix::call(&mut vm, "unfold-op", &[defs, b]).map_err(|e| format!("unfold: {}: {e}", prog.ops[i].0))?;
        prog.ops[i].1 = to_block(&mut vm, &mut prog, r)?;
        if std::env::var_os("QX_UNFOLD_DUMP").is_some() {
            eprintln!("{}: {}", prog.ops[i].0, prog.text(prog.ops[i].1));
        }
    }
    Ok(prog)
}

/// A Block of the program's store as QuenchCode data: a list an array table, a symbol a string.
fn to_value(vm: &mut Vm, prog: &Program, r: Ref) -> Value {
    match (prog.b.atom(r), prog.b.list(r)) {
        (_, Some(items)) => {
            let vs: Vec<Value> = items.iter().map(|&i| to_value(vm, prog, i)).collect();
            crate::qc::mix::list(vm, &vs)
        }
        (Atom::Sym(s), _) => vm.string(s),
        (Atom::Int(n), _) => Value::int(n),
        _ => Value::NIL,
    }
}

/// QuenchCode data (tables, or Blocks of the VM's store) back as a Block of the program's store.
fn to_block(vm: &mut Vm, prog: &mut Program, v: Value) -> Result<Ref, String> {
    if v.is_int() {
        return Ok(prog.b.int(v.as_int()));
    }
    if let Some(b) = vm.str_bytes(v) {
        let b = b.to_vec();
        return Ok(prog.b.symbol(&b));
    }
    if v.is(crate::value::TAG_TABLE) || v.is(crate::value::TAG_BLOCK) {
        let items = vm.items(v).into_iter().map(|i| to_block(vm, prog, i)).collect::<Result<Vec<_>, _>>()?;
        return Ok(prog.b.node_of(&items));
    }
    Err(format!("unfold: not Block data: {}", crate::qc::mix::shown(vm, v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "installs process-global Cranelift handler table; run with --ignored"]
    fn clif_handlers_and_trampolines_run() {
        let dir = crate::root().join("qc/ops");
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .expect("qc/ops")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "qc"))
            .collect();
        paths.sort();
        let sources: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).expect("read op")).collect();
        if BODIES.get().is_none() {
            let n = install(&sources).expect("install clif handlers");
            assert!(n > 0);
        }
        assert!(enter_fn().is_some());
        let (mut vm, _) = crate::qc::mix::vm_with_mix().expect("vm_with_mix");
        crate::lib::open_all(&mut vm);
        crate::js::open(&mut vm);
        let js_srcs = crate::js::sources().expect("js sources");
        crate::js::load(&mut vm, &js_srcs).expect("load js on clif handlers");
        let ast = crate::js::source(&mut vm, "1 + 2 * 3;", "clif.js").expect("parse");
        vm.registry.push(ast);
        let res = crate::qc::mix::call(&mut vm, crate::qc::mix::project::JS_INTERP.entry, &[ast]).expect("run js on clif handlers");
        assert_eq!(res, Value::int(7));
    }
}
