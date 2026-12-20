//! mix, the partial evaluator for QuenchCode written in QuenchCode (qc/mix-*.qc), and the
//! Futamura projections it makes: driving it from Rust, QuenchCode source as its data, and its
//! residual programs compiled by the generated QuenchCode compiler.

use crate::block::Ref;
use crate::block::write::write_str;
use crate::proto::Proto;
use crate::qc::primitives;
use crate::qc::reader::read_all;
use crate::qc::algebra::{self, FOLD, source, sources};
use crate::qc::{boot, mixrt, residual};
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{N, Roots, Vm};

/// mix's sources in load order: the specializer with its folding of facts and the recursion scheme (a subject
/// program), the resolution of subject programs to core terms, the binding-time analysis with the `mix` entry, and the
/// arity raising of the compilers the projections make. Read from disk when used (`algebra::sources`), so an edit
/// needs no rebuild.
pub const MIX: [&[&str]; 4] = [
    &[PRELUDE, FOLD, "qc/mix-spec.qc", "qc/mix-memo.qc", "qc/mix-fold.qc", "qc/mix-values.qc", "qc/mix-cells.qc"],
    &["qc/mix-resolve.qc"],
    &["qc/mix-bta.qc"],
    &["qc/mix-arity.qc", "qc/mix-inline.qc", "qc/mix-copy.qc"],
];
/// The specializer alone: the subject program of the second and third projections.
pub const SPEC: &[&str] = MIX[0];
/// What a subject program running unspecialized needs beyond QuenchCode (cells).
pub const PRELUDE: &str = "qc/mix-prelude.qc";
/// The source-level Block grammar (`block-program?`).
pub const BLOCK: &str = "qc/block.qc";

/// One consistent read of mix's inputs, with byte slices for its prelude and specializer. Kept while
/// the files it reads keep their stamps, so a projection reads and hashes them once, not per call.
pub(super) struct MixSnapshot {
    text: String,
    prelude_end: usize,
    spec_end: usize,
    hash: u32,
    /// A 64-bit digest of the text: names the snapshot in the caches' keys.
    digest: u64,
}

/// The paths of mix's sources in load order.
pub(crate) fn mix_paths() -> impl Iterator<Item = &'static str> {
    MIX.iter().flat_map(|group| group.iter().copied())
}

/// The snapshot read last, with the stamps of the files it was read from.
static SNAPSHOT: std::sync::Mutex<Option<(Vec<algebra::Stamp>, std::sync::Arc<MixSnapshot>)>> = std::sync::Mutex::new(None);

impl MixSnapshot {
    fn read() -> Result<std::sync::Arc<Self>, String> {
        let stamps = mix_paths().map(algebra::stamp).collect::<Result<Vec<_>, _>>()?;
        if let Some((_, snap)) = SNAPSHOT.lock().expect("the snapshot").as_ref().filter(|(then, _)| *then == stamps) {
            return Ok(snap.clone());
        }
        let mut text = source(PRELUDE)?;
        let prelude_end = text.len();
        for path in MIX[0].iter().skip(1) {
            text.push_str(&source(path)?);
        }
        let spec_end = text.len();
        for group in MIX.iter().skip(1) {
            for path in *group {
                text.push_str(&source(path)?);
            }
        }
        let hash = crate::hash::hash_bytes(text.as_bytes());
        let digest = boot::fnv64(&[text.as_bytes()]);
        let snap = std::sync::Arc::new(Self { text, prelude_end, spec_end, hash, digest });
        *SNAPSHOT.lock().expect("the snapshot") = Some((stamps, snap.clone()));
        Ok(snap)
    }

    fn text(&self) -> &str { &self.text }
    fn prelude(&self) -> &str { &self.text[..self.prelude_end] }
    fn spec(&self) -> &str { &self.text[..self.spec_end] }
    fn hash(&self) -> u32 { self.hash }
    fn digest(&self) -> u64 { self.digest }
}

pub(crate) fn shown(vm: &mut Vm, e: Value) -> String {
    // SAFETY: in-crate callers pass live values owned by `vm`.
    unsafe { shown_unchecked(vm, e) }
}

/// Formats a raw Value through this VM's `tostring` path.
///
/// # Safety
/// Every heap pointer in `e` must be live and owned by `vm`.
pub unsafe fn shown_unchecked(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// A VM with the compiler primitives, mix's runtime, mix and the QuenchCode compiler: its generating function.
pub fn vm_with_mix() -> Result<(Vm, Value), String> {
    let snapshot = MixSnapshot::read()?;
    vm_with_mix_snapshot(&snapshot)
}

/// A VM loaded from the caller's source snapshot, so a projection uses one consistent build input.
pub(super) fn vm_with_mix_snapshot(snapshot: &MixSnapshot) -> Result<(Vm, Value), String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    let qc = boot::pinned_compiler(&mut vm)?;
    load_chunk(&mut vm, snapshot.text(), "mix")?;
    load_chunk(&mut vm, snapshot.prelude(), "mix-prelude")?;
    load_chunk(&mut vm, &source(BLOCK)?, "block")?;
    Ok((vm, qc))
}

/// `load_source` for a chunk of mix's sources: its prototype is read from the image kept for its
/// text (`boot::image_of`), with its definitions recorded as compiling it would record them, or
/// compiled and kept (`boot::cached`).
fn load_chunk(vm: &mut Vm, src: &str, name: &str) -> Result<(), String> {
    let kind = format!("chunk-{name}");
    let proto = match boot::image_of(vm, &kind, src) {
        Some(proto) => {
            let forms = read_all(&mut vm.blocks, src.as_bytes())?;
            vm.adopt_syms();
            vm.host.defs.record(&vm.blocks, forms, false);
            proto
        }
        None => boot::cached(vm, &kind, src, |vm| boot::bootstrap(vm, src.as_bytes(), name))?,
    };
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| shown(vm, e))
}

/// Runs QuenchCode source through the QuenchCode emitter: its chunk's value.
pub fn load_source(vm: &mut Vm, src: &str, name: &str) -> Result<Value, String> {
    let proto = boot::bootstrap(vm, src.as_bytes(), name)?;
    let f = vm.load(Box::new(proto));
    let r = vm.call(f, &[]).map_err(|e| shown(vm, e))?;
    Ok(r.first().copied().unwrap_or(Value::NIL))
}

/// A value a test builds in a scope and pins for the test's VM (each test makes its own VM).
pub(crate) fn pinned(vm: &mut Vm, make: impl FnOnce(&mut Vm, &mut Roots) -> Result<Value, String>) -> Value {
    // SAFETY: in-crate callers return a live value owned by `vm` from the rooted scope.
    unsafe { pinned_unchecked(vm, make) }
}

/// Builds and pins a raw Value in the given VM.
///
/// # Safety
/// The callback must return either an immediate Value or a live heap Value owned by `vm`.
pub unsafe fn pinned_unchecked(vm: &mut Vm, make: impl FnOnce(&mut Vm, &mut Roots) -> Result<Value, String>) -> Value {
    let v = vm.rooted(|vm, r| make(vm, r).unwrap_or_else(|e| panic!("{e}")));
    vm.root_forever(v);
    v
}

/// QuenchCode source as compiler data (symbols strings, literals quoted). Unrooted: it lives
/// until the next call into the VM, so a caller that holds it across one roots it.
pub fn data(vm: &mut Vm, src: &str) -> Result<Value, String> {
    boot::source(vm, src.as_bytes())
}

/// Calls global function `name`.
pub(crate) fn call(vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, String> {
    // SAFETY: in-crate callers pass live argument values owned by `vm`.
    unsafe { call_unchecked(vm, name, args) }
}

/// Calls a named global using raw Values as arguments.
///
/// # Safety
/// Every heap pointer in `args` must be live and owned by `vm`; values that must survive a GC
/// during the call must also be rooted.
pub unsafe fn call_unchecked(vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, String> {
    let f = vm.get_global(name);
    let r = vm.call(f, args).map_err(|e| shown(vm, e))?;
    Ok(r.first().copied().unwrap_or(Value::NIL))
}

/// A list of values as an array table.
pub(crate) fn list(vm: &mut Vm, items: &[Value]) -> Value {
    // SAFETY: in-crate callers pass live values owned by `vm`.
    unsafe { list_unchecked(vm, items) }
}

/// Builds a table from raw Values.
///
/// # Safety
/// Every heap pointer in `items` must be live and owned by `vm`.
pub unsafe fn list_unchecked(vm: &mut Vm, items: &[Value]) -> Value {
    let t = vm.table();
    for (i, &v) in items.iter().enumerate() {
        vm.set(t, Value::int(i as i64 + 1), v).expect("an integer key");
    }
    t
}

/// Feed a residual back to the generated compiler as source. A definition's trailing
/// display names belong to the emitter. As source they would be a call to `names`.
pub(crate) fn compile_projected(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    let mut forms = vm.items(program);
    for form in &mut forms {
        if form.is(TAG_BLOCK) {
            let node = Ref::node(form.payload() as u32);
            let code = residual::unnamed(&mut vm.blocks, node);
            *form = vm.block_value(code);
        }
    }
    let source = list(vm, &forms);
    boot::compile_data(vm, qc, source, name)
}

/// Compiles a raw residual program Value.
///
/// # Safety
/// `program` and every heap Value reachable from it must be live and owned by `vm`.
pub unsafe fn compile_residual_unchecked(vm: &mut Vm, program: Value, name: &str) -> Result<Proto, String> {
    let src = text(vm, program);
    boot::bootstrap(vm, src.as_bytes(), name)
}

/// Program data as QuenchCode text: a string is a symbol, `(quote "s")` a string literal.
pub(crate) fn text(vm: &mut Vm, program: Value) -> String {
    // SAFETY: in-crate callers pass a live program owned by `vm`.
    unsafe { text_unchecked(vm, program) }
}

/// Reads a raw residual program Value as QuenchCode text.
///
/// # Safety
/// `program` and every heap Value reachable from it must be live and owned by `vm`.
pub unsafe fn text_unchecked(vm: &mut Vm, program: Value) -> String {
    let mut out = String::new();
    for form in vm.items(program) {
        write(vm, form, &mut out);
        out.push('\n');
    }
    out
}

/// Program data compiled by the QuenchCode compiler `qc`: the chunk's prototype.
pub(crate) fn compile_data(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    // SAFETY: in-crate callers pass live Values owned by `vm`.
    unsafe { compile_data_unchecked(vm, qc, program, name) }
}

/// Program data compiled by the QuenchCode compiler `qc`: the chunk's prototype.
///
/// # Safety
/// `qc` and `program`, including every reachable heap value, must be live and owned by `vm`.
pub unsafe fn compile_data_unchecked(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    boot::compile_data(vm, qc, program, name)
}

/// Writes program data `v`: mix's own lists are tables, the source's are Blocks.
pub(crate) fn write(vm: &mut Vm, v: Value, out: &mut String) {
    if let Some(s) = vm.str_bytes(v) {
        return out.push_str(&String::from_utf8_lossy(s));
    }
    match (v.tag(), Vm::number(v)) {
        (TAG_BLOCK, _) => {
            let r = vm.with_blocks(|_, b| residual::unnamed(b, Ref::node(v.payload() as u32)));
            vm.blocks.write(r, 0, out)
        }
        (TAG_TABLE, _) => write_table(vm, v, out),
        (_, Some(N::I(i))) => out.push_str(&i.to_string()),
        (_, Some(N::F(f))) => out.push_str(&format!("{f:?}")),
        _ if v.is_nil() => out.push_str("nil"),
        _ => out.push_str(if v == Value::TRUE { "#t" } else { "#f" }),
    }
}

/// A table of program data: `(quote "s")` is the string literal, anything else a list.
fn write_table(vm: &mut Vm, v: Value, out: &mut String) {
    let items = vm.items(v);
    let literal = match items.as_slice() {
        &[q, s] if vm.str_bytes(q) == Some(b"quote") => vm.str_bytes(s).map(<[u8]>::to_vec),
        _ => None,
    };
    match literal {
        Some(s) => write_str(&s, out),
        None => write_list(vm, &items, out),
    }
}

fn write_list(vm: &mut Vm, items: &[Value], out: &mut String) {
    out.push('(');
    for (i, &x) in items.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        write(vm, x, out);
    }
    out.push(')');
}

/// Instructions of a prototype and its nested ones.
pub fn instructions(p: &Proto) -> usize {
    p.code.len() + p.protos.iter().map(|c| instructions(c)).sum::<usize>()
}

mod analysis;
pub mod lua_cost;
pub mod project;
/// mix's laws: the projections on QuenchCode's own interpreter (`qx laws`, `cargo test mix`).
pub mod tests;
pub mod differential;
pub mod lua_tests;
/// Jones optimality per projection: the first projections are the programs, the second a compiler.
pub mod jones;
mod typed;
