//! The compiler primitives: what a compiler written in QuenchCode builds prototypes with
//! (`proto-new`, `emit`, `patch-d`, `proto-pc`, `const`, `child`, `upval`, `finish`, `proto-load`)
//! and reads its input with (`qc-read`, `kind`, `op-code`, `fail`).
//!
//! Each is one Rust function over its argument values. Natively compiled QuenchCode calls it
//! directly; bytecode calls it through the native derived from the same list (`for_primitives!`).
//!
//! A prototype under construction is a `Builder`, named in QuenchCode by an integer handle. The
//! constants it holds are kept alive by a root table pinned in the VM (`root_forever`), one row per
//! handle, so a collection during compilation cannot free them.

use crate::op::Op;
use crate::proto::{Proto, UpvalDesc, VarKind};
use crate::qc::builder::{Builder, op_named};
use crate::qc::vm_heap::kind as kind_name;
pub(crate) use crate::qc::point::hash36;
pub use crate::qc::point::hash36_unchecked;
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::Vm;

pub type Result1 = Result<Value, Value>;

/// Invokes `$m! { extra... ; "name" function, ... }` with every primitive: the one list, read by
/// the natives below and by the native compiler (which globals are primitives, and their functions).
macro_rules! for_primitives {
    ($m:path $(, $extra:tt)*) => {
        $m! {
            $($extra)* ;
            "proto-new" proto_new,
            "set-line" set_line,
            "note" note,
            "emit" emit,
            "patch-d" patch_d,
            "proto-pc" proto_pc,
            "patch-a" patch_a,
            "const" constant,
            "child" child,
            "upval" upval,
            "finish" finish,
            "proto-load" proto_load,
            "op-code" op_code,
            "quoted-str?" quoted_str,
            "source-name" source_name,
            "qc-read" qc_read,
            "kind" kind,
            "fail" fail,
            "depend!" depend,
            "assoc" assoc,
            "conj" conj,
            "copy" copy,
            "slice" slice,
            "text-split" text_split,
            "hash36" hash36,
            "code" code,
            "table-new" table_new,
        }
    };
}

/// `pub const $table`: each primitive's QuenchCode name with its native. The arguments are read
/// in place on the VM stack, never copied; a `one` primitive returns its value, an `all` one
/// every value it filled.
macro_rules! prim_natives {
    ($table:ident ; $($kind:ident $name:literal $f:path),* $(,)?) => {
        #[allow(dead_code)] // The generated native image table may be consumed by linker tooling.
        pub(crate) const $table: &[(&str, $crate::vm::NativeFn)] = &[$(($name, $crate::qc::primitives::prim_native!($kind $f))),*];
    };
}
pub(crate) use prim_natives;

macro_rules! prim_native {
    ($kind:ident $f:path) => {{
        fn native(vm: &mut $crate::vm::Vm, a: $crate::vm::Args) -> Result<usize, $crate::value::Value> {
            // SAFETY: the arguments stay on the stack below anything the primitive calls.
            let args = unsafe { &*(vm.args(a) as *const [$crate::value::Value]) };
            $crate::qc::primitives::prim_native!(@ret $kind vm a args $f)
        }
        native
    }};
    (@ret one $vm:ident $a:ident $args:ident $f:path) => {{
        let r = $f($vm, $args)?;
        Ok($vm.ret($a, &[r]))
    }};
    (@ret all $vm:ident $a:ident $args:ident $f:path) => {{
        let res = $crate::qc::rt::Results::new();
        let first = $f($vm, $args, &res)?;
        Ok($vm.ret($a, res.all(first)))
    }};
}
pub(crate) use prim_native;

macro_rules! natives {
    (; $($name:literal $f:ident),* $(,)?) => {
        prim_natives!(PRIMITIVES ; $(one $name $f),*);
    };
}

for_primitives!(natives);

/// `(code head x...)`: the residual form of head and items x..., as a Block node of the store (its
/// items converted as residual.rs converts them).
pub(crate) fn table_new(vm: &mut Vm, a: &[Value]) -> Result1 {
    let narr = int(vm, a, 0)?.max(0) as usize;
    let nrec = int(vm, a, 1)?.max(0) as usize;
    Ok(vm.heap.table_value(narr, nrec))
}

pub(crate) fn code(vm: &mut Vm, a: &[Value]) -> Result1 {
    let r = crate::qc::residual::node(&vm.host, &mut vm.blocks, a, crate::qc::residual::Mode::Code);
    vm.adopt_syms();
    Ok(vm.block_value(r))
}

/// The builders of each VM's QuenchCode compiler.
#[derive(Default)]
pub(crate) struct Builders {
    slots: Vec<Option<Builder>>,
    /// Builders whose prototypes were taken: their buffers start the next prototypes.
    spare: Vec<Builder>,
}

impl Builders {
    pub(crate) const fn new() -> Builders {
        Builders { slots: Vec::new(), spare: Vec::new() }
    }
    /// Whether no prototype is under construction.
    pub(crate) fn idle(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
    /// Re-seats empty map sentinels after an image is adopted in a new process.
    pub(crate) fn after_image_adopt(&mut self) {
        self.slots.iter_mut().flatten().for_each(Builder::after_image_adopt);
        self.spare.iter_mut().for_each(Builder::after_image_adopt);
    }
}

/// Starts the primitives' state on `vm` and registers their natives as globals.
pub fn register(vm: &mut Vm) {
    let roots = vm.table();
    vm.root_forever(roots);
    vm.host.prim_roots = roots;
    vm.host.prim_builders = Builders::new();
    for &(name, f) in PRIMITIVES {
        vm.register_native(name, f);
    }
    let par = crate::qc::native::stdlib::PRIMS.iter().find(|(name, _)| *name == crate::qc::par::NAME);
    par.into_iter().for_each(|&(name, f)| vm.register_native(name, f));
}

fn error(vm: &mut Vm, msg: &str) -> Value {
    vm.string(format!("qc: {msg}").as_bytes())
}

pub(crate) fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).copied().unwrap_or(Value::NIL)
}

#[inline(always)]
fn int(vm: &mut Vm, a: &[Value], i: usize) -> Result<i64, Value> {
    let v = arg(a, i);
    if v.is_int() { Ok(v.as_int()) } else { Err(not_int(vm, i)) }
}

#[cold]
fn not_int(vm: &mut Vm, i: usize) -> Value {
    error(vm, &format!("argument {} must be an integer", i + 1))
}

/// A 16-bit field from an integer argument: signed values wrap to their two's complement.
fn field(vm: &mut Vm, a: &[Value], i: usize) -> Result<u16, Value> {
    Ok(int(vm, a, i)? as u16)
}

fn handle(vm: &mut Vm, a: &[Value], i: usize) -> Result<usize, Value> {
    let h = int(vm, a, i)? as usize;
    let live = vm.host.prim_builders.slots.get(h).is_some_and(Option::is_some);
    if live { Ok(h) } else { Err(error(vm, "not a prototype under construction")) }
}

fn builder(vm: &mut Vm, h: usize) -> &mut Builder {
    vm.host.prim_builders.slots[h].as_mut().expect("a live handle")
}

/// The root table's row for handle `h`.
fn roots_of(vm: &mut Vm, h: usize) -> Value {
    let roots = vm.host.prim_roots;
    vm.get(roots, Value::int(h as i64))
}

fn int_value(i: usize) -> Result1 {
    Ok(Value::int(i as i64))
}

fn bytes(vm: &Vm, v: Value) -> Vec<u8> {
    vm.str_bytes(v).map(<[u8]>::to_vec).unwrap_or_default()
}

/// The string argument `i` as text ("" when it is not a string).
fn text(a: &[Value], i: usize) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(crate::vm::str_bytes_of_trusted(arg(a, i)).unwrap_or_default())
}

/// `(proto-new name params vararg chunk)`: a new prototype of chunk `chunk`.
pub(crate) fn proto_new(vm: &mut Vm, a: &[Value]) -> Result1 {
    let name = text(a, 0).into_owned();
    let params = int(vm, a, 1)? as u8;
    let vararg = arg(a, 2).truthy();
    let source = text(a, 3).into_owned();
    let h = {
        let b = &mut vm.host.prim_builders;
        let mut builder = b.spare.pop().unwrap_or_default();
        builder.start(&name, params, vararg);
        builder.proto.source = source;
        b.slots.push(Some(builder));
        b.slots.len() - 1
    };
    let row = vm.table();
    let roots = vm.host.prim_roots;
    vm.set(roots, Value::int(h as i64), row)?;
    int_value(h)
}

/// `(depend! holder slot target key generic)`: the residual bound at `target.key` relies on the
/// fact `holder.slot`; retiring that fact rebinds it to `generic` (`vm/depend.rs`).
pub(crate) fn depend(vm: &mut Vm, a: &[Value]) -> Result1 {
    vm.depend_slot(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3), arg(a, 4))?;
    Ok(Value::NIL)
}

/// `(set-line p line)`: the source line of the instructions emitted next.
pub(crate) fn set_line(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let line = int(vm, a, 1)?;
    builder(vm, h).set_line(line as u32);
    Ok(Value::NIL)
}

/// `(note p pc slot kind name)`: operand `slot` of the instruction at `pc` is the `kind` `name`.
pub(crate) fn note(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let (pc, slot) = (int(vm, a, 1)? as usize, field(vm, a, 2)? as u8);
    let kind = VarKind::from_name(vm.str_bytes(arg(a, 3)).unwrap_or_default()).ok_or_else(|| error(vm, "note: unknown kind"))?;
    builder(vm, h).note(pc, slot, kind, &text(a, 4));
    Ok(Value::NIL)
}

/// `(emit p op a b c d)`: op is an opcode (as the compilers resolve constant names) or a name.
pub(crate) fn emit(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let op = match vm.str_bytes(arg(a, 1)) {
        Some(name) => op_named(name),
        None => int(vm, a, 1).ok().and_then(|c| Op::from_u8(c as u8)),
    };
    let op = op.ok_or_else(|| error(vm, "emit: unknown op"))?;
    let [ra, b, c, d] = [field(vm, a, 2)?, field(vm, a, 3)?, field(vm, a, 4)?, field(vm, a, 5)?];
    int_value(builder(vm, h).emit(op, ra as u8, b, c, d))
}

pub(crate) fn patch_d(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let pc = int(vm, a, 1)? as usize;
    let d = i16::try_from(int(vm, a, 2)?)
        .map_err(|_| error(vm, "patch-d: jump offset out of range"))? as u16;
    let b = builder(vm, h);
    (pc < b.pc()).then(|| b.patch_d(pc, d)).ok_or_else(|| error(vm, "patch-d: no such pc"))?;
    Ok(Value::NIL)
}

/// `(proto-pc p)`: the pc the next instruction gets, where a jump lands.
pub(crate) fn proto_pc(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    int_value(builder(vm, h).pc())
}

pub(crate) fn constant(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let v = arg(a, 1);
    let k = builder(vm, h).constant(v).map_err(|e| error(vm, &e))?;
    let row = roots_of(vm, h);
    vm.set(row, Value::int(k as i64 + 1), v)?;
    int_value(k as usize)
}

/// `(child p q)`: q, finished, becomes p's nested prototype; its handle is spent.
pub(crate) fn child(vm: &mut Vm, a: &[Value]) -> Result1 {
    let (h, q) = (handle(vm, a, 0)?, handle(vm, a, 1)?);
    let (proto, row_q) = take(vm, q)?;
    let i = builder(vm, h).child(proto).map_err(|e| error(vm, &e))?;
    let row = roots_of(vm, h);
    vm.set(row, Value::int(-(q as i64)), row_q)?;
    int_value(i as usize)
}

/// `(patch-a p pc a)`: operand a of the instruction at pc is a.
pub(crate) fn patch_a(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let (pc, operand) = (int(vm, a, 1)? as usize, field(vm, a, 2)? as u8);
    let b = builder(vm, h);
    (pc < b.pc()).then(|| b.patch_a(pc, operand)).ok_or_else(|| error(vm, "patch-a: no such pc"))?;
    Ok(Value::NIL)
}

pub(crate) fn upval(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let desc = UpvalDesc { in_stack: arg(a, 1).truthy(), index: int(vm, a, 2)? as u8 };
    let i = builder(vm, h).upval(desc).map_err(|e| error(vm, &e))?;
    int_value(i as usize)
}

pub(crate) fn finish(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let (regs, sites) = (int(vm, a, 1)? as usize, field(vm, a, 2)?);
    let b = builder(vm, h);
    b.proto.sites = sites;
    b.reserve(regs).map_err(|e| error(vm, &e))?;
    Ok(Value::NIL)
}

/// Takes handle `h`'s prototype and its root row out of the tables.
fn take(vm: &mut Vm, h: usize) -> Result<(Proto, Value), Value> {
    let row = roots_of(vm, h);
    let roots = vm.host.prim_roots;
    vm.set(roots, Value::int(h as i64), Value::NIL)?;
    let p = {
        let b = &mut vm.host.prim_builders;
        let mut builder = b.slots[h].take().expect("a live handle");
        let p = builder.finish();
        b.spare.push(builder);
        p
    };
    Ok((p, row))
}

/// Takes a finished prototype out of QuenchCode's hands, for Rust (the image, the fixpoint).
pub(crate) fn take_proto(vm: &mut Vm, handle: Value) -> Option<Proto> {
    // SAFETY: internal callers pass a live compiler handle from this VM and consume the Proto
    // before allowing collection of its constants.
    unsafe { take_proto_unchecked(vm, handle) }
}

/// Takes a compiler handle's raw prototype and root row out of the VM's compiler tables.
///
/// # Safety
/// `handle` must identify a live compiler builder in `vm`. Any heap constants in the returned
/// prototype are owned by `vm` and must be rooted or loaded into that same VM before collection.
pub unsafe fn take_proto_unchecked(vm: &mut Vm, handle: Value) -> Option<Proto> {
    let h = handle.is_int().then(|| handle.as_int() as usize)?;
    let live = vm.host.prim_builders.slots.get(h).is_some_and(Option::is_some);
    if live { take(vm, h).ok().map(|(p, _)| p) } else { None }
}

pub(crate) fn proto_load(vm: &mut Vm, a: &[Value]) -> Result1 {
    let h = handle(vm, a, 0)?;
    let p = take(vm, h)?.0;
    Ok(vm.load(Box::new(p)))
}

/// `(quoted-str? q)`: whether the datum of the quote form q is a string literal (a string, not the
/// symbol a residual quotes for nil).
pub(crate) fn quoted_str(vm: &mut Vm, a: &[Value]) -> Result1 {
    let v = arg(a, 0);
    let is_str = v.tag() == TAG_BLOCK && vm.blocks.items(v.payload() as u32).get(1).is_some_and(|r| r.kind() == crate::block::Kind::Str);
    Ok(Value::bool(is_str))
}

/// `(source-name s)`: the name `s` has before its uniquing suffix (`x%7` is `x`).
pub(crate) fn source_name(vm: &mut Vm, a: &[Value]) -> Result1 {
    let s = text(a, 0).into_owned();
    let base = s.rfind('%').map_or(s.as_str(), |i| &s[..i]).to_owned();
    Ok(vm.string(base.as_bytes()))
}

pub(crate) fn op_code(vm: &mut Vm, a: &[Value]) -> Result1 {
    Ok(vm.str_bytes(arg(a, 0)).and_then(op_named).map_or(Value::NIL, |op| Value::int(op as i64)))
}

/// `(qc-read source)`: the forms of `source` as compiler input data (see `reader`).
pub(crate) fn qc_read(vm: &mut Vm, a: &[Value]) -> Result1 {
    let src = bytes(vm, arg(a, 0));
    crate::qc::boot::source(vm, &src).map_err(|e| vm.string(e.as_bytes()))
}

pub(crate) fn kind(vm: &mut Vm, a: &[Value]) -> Result1 {
    Ok(vm.name_value(kind_name(arg(a, 0))))
}

pub(crate) fn fail(_vm: &mut Vm, a: &[Value]) -> Result1 {
    Err(arg(a, 0))
}

/// `(copy t)`: a new table with `t`'s entries (any other value is itself). The compiler copies
/// only a value it cannot prove unique (`expand/unique.rs`).
pub(crate) fn copy(vm: &mut Vm, a: &[Value]) -> Result1 {
    let t = arg(a, 0);
    if let Some(id) = t.record_id() { return Ok(vm.copy_record(id)); }
    if t.tag() != TAG_TABLE {
        return Ok(t);
    }
    // SAFETY: `t` is a live table of the heap it came from.
    Ok(Value::ptr(TAG_TABLE, unsafe { vm.heap.table_copy(t.as_ptr()) }))
}

/// `(slice x i j)`: a new table of the items i to j of `x` (a table or a Block), read as `get`
/// reads them: nil past its items, so the table holds j - i + 1 slots, its nils among them.
pub(crate) fn slice(vm: &mut Vm, a: &[Value]) -> Result1 {
    let x = arg(a, 0);
    let (i, j) = (int(vm, a, 1)?, int(vm, a, 2)?);
    let n = (j - i + 1).max(0) as usize;
    let out = vm.heap.table_value(n, 0);
    for k in 0..n {
        let v = vm.index_value(x, Value::int(i + k as i64))?;
        vm.set(out, Value::int(k as i64 + 1), v)?;
    }
    Ok(out)
}

/// `text-split(s, sep)`: the parts of the text `s` (a string or a name) between the byte `sep`, as
/// a table of strings (the printers of qc/rust-ops.qc split an op's `OP:FACT` name with it).
pub fn text_split(vm: &mut Vm, a: &[Value]) -> Result1 {
    let src = bytes(vm, arg(a, 0));
    let sep = bytes(vm, arg(a, 1)).first().copied().unwrap_or(b':');
    let parts: Vec<Vec<u8>> = src.split(|&b| b == sep).map(<[u8]>::to_vec).collect();
    let out = vm.heap.table_value(parts.len(), 0);
    for (k, part) in parts.iter().enumerate() {
        let v = vm.string(part);
        vm.set(out, Value::int(k as i64 + 1), v)?;
    }
    Ok(out)
}

/// `t` copied to change: a table copied, a Block a fresh node of its items (`residual::copy_node`).
fn copy_for_update(vm: &mut Vm, a: &[Value]) -> Result1 {
    let t = arg(a, 0);
    if t.record_id().is_some() || t.tag() != TAG_BLOCK {
        return copy(vm, a);
    }
    let r = crate::qc::residual::copy_node(vm.host.code_from, &mut vm.blocks, crate::block::Ref::node(t.payload() as u32));
    vm.adopt_syms();
    Ok(vm.block_value(r))
}

/// Update the private copy using its own storage representation. A Block stores
/// residual items and uses the same conversion rules as a QuenchCode put!.
fn update_copy(vm: &mut Vm, c: Value, key: Value, value: Value) -> Result1 {
    if c.is(TAG_BLOCK) {
        vm.block_put(c, key, value)?;
    } else {
        vm.set(c, key, value)?;
    }
    Ok(c)
}

/// `(assoc t k v)`: `t` with `k` set to `v`, a new table.
pub(crate) fn assoc(vm: &mut Vm, a: &[Value]) -> Result1 {
    let c = copy_for_update(vm, a)?;
    update_copy(vm, c, arg(a, 1), arg(a, 2))
}

/// `(conj l v)`: `l` with `v` appended, a new table.
pub(crate) fn conj(vm: &mut Vm, a: &[Value]) -> Result1 {
    let c = copy_for_update(vm, a)?;
    let n = if c.tag() == TAG_BLOCK { vm.block_len(c) } else { vm.raw_len(c).unwrap_or(0) };
    let end = n as i64 + 1;
    update_copy(vm, c, Value::int(end), arg(a, 1))
}
