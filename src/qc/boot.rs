//! The QuenchCode compiler: the generating extension cogen makes of qc-interp (the seed,
//! qc/gen/qc-compiler.qc, loaded as bytecode) takes source to a residual Block program, and the
//! QuenchCode emitter (qc-emit.qc, natively compiled) takes that to prototypes. Running a chunk,
//! and taking its prototype.

use std::path::{Path, PathBuf};

use crate::block::Ref;
use crate::hash::hash_bytes;
use crate::proto::Proto;
use crate::qc::image;
use crate::qc::mix::shown;
use crate::qc::primitives::take_proto;
use crate::qc::primitives;
use crate::qc::reader::{read_all, read_data};
use crate::value::Value;
use crate::vm::{Roots, Vm};

/// Runs a chunk: its results.
pub(crate) fn run(vm: &mut Vm, p: Proto) -> Result<Vec<Value>, String> {
    // SAFETY: in-crate prototypes are built from live Values owned by this VM.
    unsafe { run_unchecked(vm, p) }
}

/// Runs a chunk containing unchecked constants, returning its raw Values.
///
/// # Safety
/// Every heap Value in `p` and its nested prototypes must be live and owned by `vm`. Values that
/// must survive a collection during execution must be reachable from a root.
pub unsafe fn run_unchecked(vm: &mut Vm, p: Proto) -> Result<Vec<Value>, String> {
    let f = vm.load(Box::new(p));
    vm.call(f, &[]).map_err(|e| shown(vm, e))
}

/// The generated QuenchCode compiler's path, relative to the crate root.
macro_rules! seed_path {
    () => {
        "qc/gen/qc-compiler.qc"
    };
}
pub(crate) use seed_path;
pub const SEED_PATH: &str = seed_path!();

/// The generated QuenchCode compiler, as built in.
pub const SEED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", seed_path!()));

/// The QuenchCode compiler (the seed, compiled to bytecode by the bootstrap when QuenchCode first
/// needs compiling) on `vm`: its generating function, rooted in `r`. The seed is the one on disk
/// when a dev session adopted it (`disk`).
pub fn compiler(vm: &mut Vm, r: &mut Roots) -> Result<Value, String> {
    compiler_of(vm, r, super::disk::seed())
}

/// The QuenchCode compiler from the seed text `seed` (a session reads it from disk, so a
/// regenerated seed takes effect without a rebuild), rooted in `r`.
pub fn compiler_of(vm: &mut Vm, r: &mut Roots, seed: &str) -> Result<Value, String> {
    let proto = seed_proto(vm, seed)?;
    let f = run(vm, proto)?.first().copied().ok_or("qc: the seed has no entry")?;
    Ok(r.push(vm, f))
}

/// The QuenchCode compiler on `vm` for as long as `vm` lives: for a VM that keeps its compiler
/// (installed once per VM, as a session or a worker does).
pub fn pinned_compiler(vm: &mut Vm) -> Result<Value, String> {
    pinned_compiler_of(vm, super::disk::seed())
}

/// `pinned_compiler`, from the seed text `seed`.
pub fn pinned_compiler_of(vm: &mut Vm, seed: &str) -> Result<Value, String> {
    let f = vm.rooted(|vm, r| compiler_of(vm, r, seed))?;
    vm.root_forever(f);
    Ok(f)
}

/// QuenchCode source read into the VM's Block store: the list of its forms as compiler input.
pub fn source(vm: &mut Vm, src: &[u8]) -> Result<Value, String> {
    let forms = read_all(&mut vm.blocks, src)?;
    vm.adopt_syms();
    Ok(vm.block_value(forms))
}

/// Quoted data's text, as `Blocks::write` writes it, read back into the VM's Block store: its
/// first datum. Natively compiled programs make their quoted constants so.
pub fn datum(vm: &mut Vm, text: &[u8]) -> Value {
    let forms = read_data(&mut vm.blocks, text).expect("written data reads back");
    vm.adopt_syms();
    let first = vm.blocks.list(forms).and_then(|items| items.first().copied()).unwrap_or(Ref::NIL);
    vm.block_value(first)
}

/// QuenchCode `src` compiled by the QuenchCode emitter (`emit_expanded`), its quoted data in the
/// VM's store.
pub fn bootstrap(vm: &mut Vm, src: &[u8], name: &str) -> Result<Proto, String> {
    let forms = read_all(&mut vm.blocks, src)?;
    vm.adopt_syms();
    compile_forms(vm, Compiler::Bootstrap, forms, name)
}

/// Which compiler takes a chunk's forms: the QuenchCode emitter on expanded forms, or the QuenchCode
/// compiler (its generating function, `compiler`).
#[derive(Clone, Copy)]
pub enum Compiler {
    Bootstrap,
    Seed(Value),
}

/// The chunk of `forms` (a list of source forms in the VM's store) compiled by `by`, its
/// definitions recorded (`par::defs`) so a worker VM loads the same code.
pub(crate) fn compile_forms(vm: &mut Vm, by: Compiler, forms: Ref, name: &str) -> Result<Proto, String> {
    // SAFETY: the Seed variant is created only from this VM's compiler Value in trusted callers.
    unsafe { compile_forms_unchecked(vm, by, forms, name) }
}

/// Compiles forms using a raw compiler Value when `by` is `Compiler::Seed`.
///
/// # Safety
/// If `by` is `Compiler::Seed(qc)`, `qc` must be a live function Value owned by `vm`. Values it
/// returns must also belong to `vm` and obey its rooting rules.
pub unsafe fn compile_forms_unchecked(vm: &mut Vm, by: Compiler, forms: Ref, name: &str) -> Result<Proto, String> {
    vm.host.defs.record(&vm.blocks, forms, matches!(by, Compiler::Seed(_)));
    match by {
        Compiler::Bootstrap => {
            let expanded = vm.with_blocks(|_, b| expand_chunk(b, forms))?;
            emit_expanded(vm, expanded, name)
        }
        Compiler::Seed(qc) => {
            let expanded = vm.with_blocks(|_, b| expand_chunk(b, forms))?;
            let data = vm.block_value(expanded);
            compile_data(vm, qc, data, name)
        }
    }
}

/// The chunk `forms` (a list of source forms in `src`) expanded: a node of the expanded forms, in
/// `src`, the input of the QuenchCode compiler (`emit_expanded`).
pub fn expand_chunk(src: &mut crate::block::Blocks, forms: Ref) -> Result<Ref, String> {
    let forms = src.list(forms).ok_or("qc: a chunk is a list of forms")?.to_vec();
    let forms = crate::qc::expand::expand_all(src, &forms, crate::qc::native::stdlib::PRIM_OPS);
    Ok(src.node_of(&forms))
}

/// The seed's prototype, compiled by the QuenchCode compiler (`cached`).
fn seed_proto(vm: &mut Vm, seed: &str) -> Result<Proto, String> {
    cached(vm, "seed", seed, |vm| bootstrap(vm, seed.as_bytes(), "qc-compiler"))
}

/// The prototype `make` compiles from `text` (its whole input): its image when one was written for
/// this text by this executable (the compilers and the image format are the executable's), else
/// `make`'s, whose image is then written for the next run.
pub fn cached(vm: &mut Vm, kind: &str, text: &str, make: impl FnOnce(&mut Vm) -> Result<Proto, String>) -> Result<Proto, String> {
    if let Some(p) = image_of(vm, kind, text) {
        return Ok(p);
    }
    let proto = make(vm)?;
    keep(kind, text, &vm.with_blocks(|vm, b| image::write(vm, b, &proto)));
    Ok(proto)
}

/// The text `make` produces from `text` (its whole input), kept beside the executable's images:
/// read back when this executable made it for this text, else made and kept.
pub fn cached_text(kind: &str, text: &str, make: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    if let Some(kept) = image_path(kind, text).and_then(|(path, _)| std::fs::read_to_string(path).ok()) {
        return Ok(kept);
    }
    let made = make()?;
    keep(kind, text, made.as_bytes());
    Ok(made)
}

/// The prototype of the image written for `text`, if there is one.
pub fn image_of(vm: &mut Vm, kind: &str, text: &str) -> Option<Proto> {
    let bytes = std::fs::read(image_path(kind, text)?.0).ok()?;
    vm.with_blocks(|vm, b| image::read(vm, b, &bytes)).ok()
}

/// Writes `bytes` as the image of `text`, replacing its source's stale ones.
pub fn keep(kind: &str, text: &str, bytes: &[u8]) {
    if let Some((path, source)) = image_path(kind, text) {
        write_atomically(&path, bytes);
        drop_stale(&path, &source);
    }
}

/// Where the image of `text` made by the running executable lives, and the prefix its source's
/// images share: beside the executable, named by its kind, the text's hash and length, then the
/// executable's size and modification time.
fn image_path(kind: &str, text: &str) -> Option<(PathBuf, String)> {
    let exe = std::env::current_exe().ok()?;
    let meta = exe.metadata().ok()?;
    let stamp = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let source = format!("{kind}-{:08x}-{}-", hash_bytes(text.as_bytes()), text.len());
    let path = exe.parent()?.join(IMAGES).join(format!("{source}{}-{stamp}.img", meta.len()));
    Some((path, source))
}

/// Removes the entries of a cache directory whose names start with `prefix` other than `kept` and
/// the files named after it (its `.qcode`),
/// so writing `kept` replaces the stale entries of its source: one entry per source, never more.
pub fn drop_stale(kept: &Path, prefix: &str) {
    let Some(dir) = kept.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(prefix) && !kept.file_name().is_some_and(|k| name.starts_with(&*k.to_string_lossy())) {
            _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The directory of compiled images beside the executable.
const IMAGES: &str = "qc-images";

/// Writes `bytes` to `path` through a temporary file renamed over it, so a concurrent reader sees
/// a whole image or none; a failure leaves the next run to compile again.
fn write_atomically(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension(format!("{}-{:?}.tmp", std::process::id(), std::thread::current().id()));
    let written = path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&tmp, bytes).is_ok();
    if !(written && std::fs::rename(&tmp, path).is_ok()) {
        _ = std::fs::remove_file(&tmp);
    }
}

/// Runs generated compiler `f` on `args`: its residual program, whose nodes are code (the store
/// as it is now is source data, which the residual keeps as it is).
pub(crate) fn generate(vm: &mut Vm, f: Value, args: &[Value]) -> Result<Value, String> {
    // SAFETY: internal callers use live Values owned by this VM.
    unsafe { generate_unchecked(vm, f, args) }
}

/// Runs a raw compiler Value on raw arguments and returns its residual Value.
///
/// # Safety
/// Every heap Value in `f` and `args` must be live and owned by `vm`; values held across calls that
/// can collect must be rooted.
pub unsafe fn generate_unchecked(vm: &mut Vm, f: Value, args: &[Value]) -> Result<Value, String> {
    if vm.host.records.is_some() {
        return Err("cannot start a nested compiler run with live scratch records".into());
    }
    vm.host.code_from = vm.blocks.nodes();
    let native = vm.host.program_entries[super::native::Program::LuaGen as usize];
    if f == native && !native.is_nil() {
        vm.host.records = Some(Default::default());
        let result = vm.call(f, args).map_err(|e| shown(vm, e));
        let records = vm.host.records.take().expect("native compiler records");
        let result = result?.first().copied().ok_or("qc: no residual program")?;
        return records.materialize(vm, result).map_err(|e| shown(vm, e));
    }
    let r = vm.call(f, args).map_err(|e| shown(vm, e))?;
    r.first().copied().ok_or_else(|| "qc: no residual program".into())
}

/// Program data compiled by the QuenchCode compiler `qc`: the chunk's prototype. Its residual's
/// nodes are dropped from the store once compiled.
pub(crate) fn compile_data(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    // SAFETY: internal callers pass a live compiler and program from this VM.
    unsafe { compile_data_unchecked(vm, qc, program, name) }
}

/// Compiles raw QuenchCode program data using a raw compiler Value.
///
/// # Safety
/// `qc` and `program` must be live Values owned by `vm`. Any heap Value retained across a
/// collection during compilation must be rooted.
pub unsafe fn compile_data_unchecked(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    let svals = vm.table();
    vm.set(svals, Value::int(1), program).map_err(|e| shown(vm, e))?;
    let prefix = vm.string(b"qc%");
    let mark = vm.blocks.mark();
    let r = generate(vm, qc, &[svals, prefix])?;
    let proto = residual(vm, r, name);
    vm.blocks.truncate(mark);
    proto
}

/// The residual program `r` a generated compiler returned, compiled by the QuenchCode emitter.
pub(crate) fn residual(vm: &mut Vm, r: Value, name: &str) -> Result<Proto, String> {
    // SAFETY: internal callers pass a residual built by this VM.
    unsafe { residual_unchecked(vm, r, name) }
}

/// Compiles a raw residual program Value with this VM's QuenchCode emitter.
///
/// # Safety
/// `r` must be a live residual Value owned by `vm`.
pub unsafe fn residual_unchecked(vm: &mut Vm, r: Value, name: &str) -> Result<Proto, String> {
    let forms = vm.with_blocks(|vm, b| crate::qc::residual::chunk(vm, b, r));
    let expanded = vm.with_blocks(|_, b| expand_chunk(b, forms))?;
    emit_expanded(vm, expanded, name)
}

/// The global holding a VM's QuenchCode compiler: hyphenated, so no QuenchCode name reaches it.
const EMITTER: &str = "qc-emit";

/// The QuenchCode compiler (qc-emit.qc, natively compiled into the binary) on `vm`: installed once
/// per VM, kept as the global `qc-emit`.
pub fn emitter(vm: &mut Vm) -> Result<Value, String> {
    let f = vm.get_global(EMITTER);
    if !f.is_nil() {
        return Ok(f);
    }
    if vm.host.prim_roots.is_nil() {
        primitives::register(vm);
    }
    let f = crate::qc::native::emit::install(vm).map_err(|e| shown(vm, e))?;
    vm.set_global(EMITTER, f);
    Ok(f)
}

/// The prototype of the chunk `forms` (a node of expanded forms in the VM's store) named `name`,
/// compiled by the QuenchCode compiler (`emitter`).
pub fn emit_expanded(vm: &mut Vm, forms: Ref, name: &str) -> Result<Proto, String> {
    let entry = emitter(vm)?;
    let forms = vm.block_value(forms);
    let name = vm.string(name.as_bytes());
    let handle = vm.call(entry, &[forms, name]).map_err(|e| shown(vm, e))?.first().copied().unwrap_or(Value::NIL);
    take_proto(vm, handle).ok_or_else(|| "qc: the QuenchCode compiler made no prototype".to_string())
}

/// QuenchCode `src` compiled by the QuenchCode compiler `qc` (see `compiler`), its derived forms
/// expanded first.
pub(crate) fn compile(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    // SAFETY: internal callers pass a live compiler Value from this VM.
    unsafe { compile_unchecked(vm, qc, src, name) }
}

/// Compiles source with a raw QuenchCode compiler Value.
///
/// # Safety
/// `qc` must be a live function Value owned by `vm`; values it returns must also belong to `vm`
/// and obey its rooting rules.
pub unsafe fn compile_unchecked(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    let forms = read_all(&mut vm.blocks, src)?;
    vm.adopt_syms();
    compile_forms(vm, Compiler::Seed(qc), forms, name)
}

