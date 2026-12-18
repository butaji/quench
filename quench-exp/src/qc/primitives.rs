//! The compiler primitives: native functions through which a compiler written in QuenchCode
//! builds prototypes (`proto-new`, `emit`, `patch-d`, `proto-pc`, `const`, `child`, `upval`, `finish`,
//! `proto-load`), plus what such a compiler needs to read its input (`qc-read`, `kind`,
//! `op-code`, `fail`).
//!
//! A prototype under construction is a `Builder`, named in QuenchCode by an integer handle. The
//! constants it holds are kept alive by a root table in the VM registry (one row per handle), so
//! a collection during compilation cannot free them.

use std::cell::RefCell;

use crate::op::Op;
use crate::proto::{Proto, UpvalDesc, VarKind};
use crate::qc::builder::{Builder, op_named};
use crate::qc::reader::read_all;
use crate::qc::vm_heap::{kind, source_data};
use crate::tree::Tree;
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

const PRIMITIVES: &[(&str, NativeFn)] = &[
    ("proto-new", proto_new),
    ("set-line", set_line),
    ("note", note),
    ("emit", emit),
    ("patch-d", patch_d),
    ("proto-pc", proto_pc),
    ("const", constant),
    ("child", child),
    ("upval", upval),
    ("finish", finish),
    ("proto-load", proto_load),
    ("op-code", op_code),
    ("qc-read", qc_read),
    ("kind", kind_of),
    ("fail", fail),
];

/// The builders of the VM that registered the primitives last on this thread.
struct Builders {
    slots: Vec<Option<Builder>>,
    /// Index in `vm.registry` of the root table: handle → table of the values it keeps alive.
    roots: usize,
}

thread_local! {
    static BUILDERS: RefCell<Builders> = const { RefCell::new(Builders { slots: Vec::new(), roots: 0 }) };
}

pub fn register(vm: &mut Vm) {
    let roots = vm.table();
    vm.registry.push(roots);
    let roots = vm.registry.len() - 1;
    BUILDERS.with_borrow_mut(|b| *b = Builders { slots: Vec::new(), roots });
    for &(name, f) in PRIMITIVES {
        vm.register_native(name, f);
    }
}

fn error(vm: &mut Vm, msg: &str) -> Value {
    vm.string(format!("qc: {msg}").as_bytes())
}

fn int(vm: &mut Vm, a: Args, i: usize) -> Result<i64, Value> {
    let v = vm.arg(a, i);
    if v.is_int() { Ok(v.as_int()) } else { Err(error(vm, &format!("argument {} must be an integer", i + 1))) }
}

/// A 16-bit field from an integer argument: signed values wrap to their two's complement.
fn field(vm: &mut Vm, a: Args, i: usize) -> Result<u16, Value> {
    Ok(int(vm, a, i)? as u16)
}

fn handle(vm: &mut Vm, a: Args, i: usize) -> Result<usize, Value> {
    let h = int(vm, a, i)? as usize;
    let live = BUILDERS.with_borrow(|b| b.slots.get(h).is_some_and(Option::is_some));
    if live { Ok(h) } else { Err(error(vm, "not a prototype under construction")) }
}

fn with<T>(h: usize, f: impl FnOnce(&mut Builder) -> T) -> T {
    BUILDERS.with_borrow_mut(|b| f(b.slots[h].as_mut().expect("a live handle")))
}

/// The root table's row for handle `h`.
fn roots_of(vm: &mut Vm, h: usize) -> Value {
    let roots = vm.registry[BUILDERS.with_borrow(|b| b.roots)];
    vm.get(roots, Value::int(h as i64))
}

fn ret_int(vm: &mut Vm, a: Args, i: usize) -> Result<usize, Value> {
    Ok(vm.ret(a, &[Value::int(i as i64)]))
}

/// The string argument `i` as text ("" when it is not a string).
fn text(vm: &mut Vm, a: Args, i: usize) -> String {
    let v = vm.arg(a, i);
    vm.str_bytes(v).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
}

/// `(proto-new name params vararg chunk)`: a new prototype of chunk `chunk`.
fn proto_new(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let name = text(vm, a, 0);
    let params = int(vm, a, 1)? as u8;
    let vararg = vm.arg(a, 2).truthy();
    let source = text(vm, a, 3);
    let (h, roots) = BUILDERS.with_borrow_mut(|b| {
        let mut builder = Builder::new(&name, params, vararg);
        builder.proto.source = source;
        b.slots.push(Some(builder));
        (b.slots.len() - 1, b.roots)
    });
    let row = vm.table();
    let roots = vm.registry[roots];
    vm.set(roots, Value::int(h as i64), row)?;
    ret_int(vm, a, h)
}

/// `(set-line p line)`: the source line of the instructions emitted next.
fn set_line(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let line = int(vm, a, 1)?;
    with(h, |b| b.set_line(line as u32));
    Ok(0)
}

/// `(note p pc slot kind name)`: operand `slot` of the instruction at `pc` is the `kind` `name`.
fn note(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let (pc, slot) = (int(vm, a, 1)? as usize, field(vm, a, 2)? as u8);
    let kind = text(vm, a, 3);
    let kind = VarKind::from_name(kind.as_bytes()).ok_or_else(|| error(vm, "note: unknown kind"))?;
    let name = text(vm, a, 4);
    with(h, |b| b.note(pc, slot, kind, &name));
    Ok(0)
}

/// `(emit p op a b c d)`: op is an opcode (as the compiler resolves constant names) or a name.
fn emit(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let op = vm.arg(a, 1);
    let op = match vm.str_bytes(op) {
        Some(name) => op_named(name),
        None => int(vm, a, 1).ok().and_then(|c| Op::from_u8(c as u8)),
    };
    let op = op.ok_or_else(|| error(vm, "emit: unknown op"))?;
    let [ra, b, c, d] = [field(vm, a, 2)?, field(vm, a, 3)?, field(vm, a, 4)?, field(vm, a, 5)?];
    let pc = with(h, |bl| bl.emit(op, ra as u8, b, c, d));
    ret_int(vm, a, pc)
}

fn patch_d(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let (pc, d) = (int(vm, a, 1)? as usize, field(vm, a, 2)?);
    with(h, |b| (pc < b.pc()).then(|| b.patch_d(pc, d))).ok_or_else(|| error(vm, "patch-d: no such pc"))?;
    Ok(0)
}

/// `(proto-pc p)`: the pc the next instruction gets, where a jump lands.
fn proto_pc(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let pc = with(h, |b| b.pc());
    ret_int(vm, a, pc)
}

fn constant(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let v = vm.arg(a, 1);
    let k = with(h, |b| b.constant(v)).map_err(|e| error(vm, &e))?;
    let row = roots_of(vm, h);
    vm.set(row, Value::int(k as i64 + 1), v)?;
    ret_int(vm, a, k as usize)
}

/// `(child p q)`: q, finished, becomes p's nested prototype; its handle is spent.
fn child(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (h, q) = (handle(vm, a, 0)?, handle(vm, a, 1)?);
    let proto = take(vm, q);
    let i = with(h, |b| b.child(proto.0)).map_err(|e| error(vm, &e))?;
    let row = roots_of(vm, h);
    vm.set(row, Value::int(-(q as i64)), proto.1)?;
    ret_int(vm, a, i as usize)
}

fn upval(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let desc = UpvalDesc { in_stack: vm.arg(a, 1).truthy(), index: int(vm, a, 2)? as u8 };
    let i = with(h, |b| b.upval(desc)).map_err(|e| error(vm, &e))?;
    ret_int(vm, a, i as usize)
}

fn finish(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let (regs, sites) = (int(vm, a, 1)? as usize, field(vm, a, 2)?);
    with(h, |b| {
        b.proto.sites = sites;
        b.reserve(regs)
    })
    .map_err(|e| error(vm, &e))?;
    Ok(0)
}

/// Takes handle `h`'s prototype and its root row out of the tables.
fn take(vm: &mut Vm, h: usize) -> (Proto, Value) {
    let row = roots_of(vm, h);
    let roots = vm.registry[BUILDERS.with_borrow(|b| b.roots)];
    vm.set(roots, Value::int(h as i64), Value::NIL).expect("an integer key");
    let b = BUILDERS.with_borrow_mut(|b| b.slots[h].take().expect("a live handle"));
    (b.finish(), row)
}

/// Takes a finished prototype out of QuenchCode's hands, for Rust (the image, the fixpoint).
pub fn take_proto(vm: &mut Vm, handle: Value) -> Option<Proto> {
    let h = handle.is_int().then(|| handle.as_int() as usize)?;
    let live = BUILDERS.with_borrow(|b| b.slots.get(h).is_some_and(Option::is_some));
    live.then(|| take(vm, h).0)
}

fn proto_load(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let h = handle(vm, a, 0)?;
    let p = take(vm, h).0;
    let f = vm.load(Box::new(p));
    Ok(vm.ret(a, &[f]))
}

fn op_code(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let name = vm.arg(a, 0);
    match vm.str_bytes(name).and_then(op_named) {
        Some(op) => ret_int(vm, a, op as usize),
        None => Ok(vm.ret(a, &[Value::NIL])),
    }
}

/// `(qc-read source)`: the forms of `source` as compiler input data (see `source_data`).
fn qc_read(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let src = vm.arg(a, 0);
    let src = vm.str_bytes(src).map(<[u8]>::to_vec).unwrap_or_default();
    let forms = read_all(&src).map_err(|e| vm.string(e.as_bytes()))?;
    let data = vm.from_tree(&Tree::List(forms.iter().map(source_data).collect()));
    Ok(vm.ret(a, &[data]))
}

fn kind_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let k = vm.string(kind(vm.arg(a, 0)).as_bytes());
    Ok(vm.ret(a, &[k]))
}

fn fail(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    Err(vm.arg(a, 0))
}
