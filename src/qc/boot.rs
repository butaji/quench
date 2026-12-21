//! The QuenchCode compiler: the generating extension cogen makes of qc-interp (the seed,
//! qc/gen/qc-compiler.qc, loaded as bytecode) takes source to a residual Block program, and the
//! QuenchCode emitter (qc-emit.qc, natively compiled) takes that to prototypes. Running a chunk,
//! and taking its prototype.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::block::Ref;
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
pub const SEED_PATH: &str = seed_path!();

/// The generated QuenchCode compiler, as built in.
pub const SEED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", seed_path!()));

/// The QuenchCode compiler (the seed, compiled to bytecode by the bootstrap when QuenchCode first
/// needs compiling) on `vm`: its generating function, rooted in `r`.
pub fn compiler(vm: &mut Vm, r: &mut Roots) -> Result<Value, String> {
    compiler_of(vm, r, SEED)
}

/// The QuenchCode compiler from the seed text `seed`, rooted in `r`.
pub fn compiler_of(vm: &mut Vm, r: &mut Roots, seed: &str) -> Result<Value, String> {
    let proto = seed_proto(vm, seed)?;
    let f = run(vm, proto)?.first().copied().ok_or("qc: the seed has no entry")?;
    Ok(r.push(vm, f))
}

/// The QuenchCode compiler on `vm` for as long as `vm` lives: for a VM that keeps its compiler
/// (installed once per VM, as a session or a worker does).
pub fn pinned_compiler(vm: &mut Vm) -> Result<Value, String> {
    pinned_compiler_of(vm, SEED)
}

/// `pinned_compiler`, from the seed text `seed`.
pub fn pinned_compiler_of(vm: &mut Vm, seed: &str) -> Result<Value, String> {
    let f = vm.rooted(|vm, r| compiler_of(vm, r, seed))?;
    vm.root_forever(f);
    Ok(f)
}

/// A VM and its QuenchCode compiler, as used by a fresh session.
pub fn startup() -> Result<(Vm, Value), String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    let qc = pinned_compiler_of(&mut vm, SEED)?;
    Ok((vm, qc))
}

/// Runs a QuenchCode script file, including Lua-style `arg` setup and printing its first result.
/// The caller retains ownership of the VM and is responsible for flushing it.
///
/// # Safety
/// `qc` must be a live QuenchCode compiler function owned by `vm`.
pub unsafe fn run_script(vm: &mut Vm, qc: Value, args: &[&[u8]]) -> Result<(), String> {
    let script = args.first().ok_or("usage: FILE.qc [args]")?;
    let name = String::from_utf8_lossy(script);
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(script);
    let src = std::fs::read(path).map_err(|e| format!("cannot open {name}: {e}"))?;
    crate::qc::purity::check(&name, &String::from_utf8_lossy(&src))?;
    // SAFETY: the caller guarantees `qc` belongs to `vm`.
    let proto = unsafe { compile_unchecked(vm, qc, &src, &name) }?;
    crate::lua::load::set_arg(vm, args);
    // SAFETY: the prototype was compiled by this VM from its live compiler and source.
    let values = unsafe { run_unchecked(vm, proto) }?;
    if let Some(&value) = values.first().filter(|&&v| v != Value::NIL) {
        let text = shown(vm, value);
        vm.write(text.as_bytes());
        vm.write(b"\n");
    }
    Ok(())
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
/// this text by this executable's build (`build_key`), else `make`'s, whose image is then written
/// for the next run and read back. A miss compiles on a temporary VM whose allocations stay outside
/// the image arena, so a cold build's startup heap is exactly a warm build's and never retains the
/// parser's or emitter's working Block trees.
pub fn cached(vm: &mut Vm, kind: &str, text: &str, make: impl FnOnce(&mut Vm) -> Result<Proto, String> + Send) -> Result<Proto, String> {
    let bytes = made_once(kind, text, || read_image(kind, text), || {
        std::thread::scope(|s| {
            s.spawn(|| -> Result<Vec<u8>, String> {
                crate::image::alloc::system_thread();
                let mut temp = Vm::new();
                let proto = make(&mut temp)?;
                let bytes = temp.with_blocks(|temp, b| image::write(temp, b, &proto));
                keep(kind, text, &bytes);
                Ok(bytes)
            })
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    })?;
    vm.with_blocks(|vm, b| image::read(vm, b, &bytes))
}

/// `cached`, compiling and keeping the definitions in `vm` for `par-map`'s workers (mix's chunks).
pub(crate) fn cached_defined(vm: &mut Vm, kind: &str, text: &str, make: impl FnOnce(&mut Vm) -> Result<Proto, String>) -> Result<Proto, String> {
    if let Some(p) = image_of(vm, kind, text) {
        return Ok(p);
    }
    let proto = make(vm)?;
    keep(kind, text, &vm.with_blocks(|vm, b| image::write(vm, b, &proto)));
    Ok(proto)
}

/// The text `make` produces from `text` (its whole input), kept beside the executable's images:
/// read back when this build made it for this text, else made and kept.
pub fn cached_text(kind: &str, text: &str, make: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    let kept = || read_image(kind, text).and_then(|bytes| String::from_utf8(bytes).ok());
    made_once(kind, text, kept, || {
        let made = make()?;
        keep(kind, text, made.as_bytes());
        Ok(made)
    })
}

/// The entry of `text` read back by `kept`, else made by `make` (which keeps it) by one maker at a time
/// across every process and thread sharing the cache: a maker holds the entry's lock while it makes it,
/// and whoever waited on the lock reads what it kept instead of making the entry again.
fn made_once<T>(kind: &str, text: &str, kept: impl Fn() -> Option<T>, make: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if let Some(v) = kept() {
        return Ok(v);
    }
    let lock = image_path(kind, text).and_then(|path| {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let file = std::fs::File::create(path.with_extension("lock")).ok()?;
        file.lock().ok()?;
        Some(file)
    });
    if lock.is_some()
        && let Some(v) = kept()
    {
        return Ok(v);
    }
    // The lock (if any) is released when `lock` drops, after `make` has kept the entry.
    let made = make();
    drop(lock);
    made
}

/// The prototype of the image written for `text`, if there is one.
pub fn image_of(vm: &mut Vm, kind: &str, text: &str) -> Option<Proto> {
    let bytes = read_image(kind, text)?;
    vm.with_blocks(|vm, b| image::read(vm, b, &bytes)).ok()
}

/// Writes `bytes` as the image of `text`, under this build's key; the cache then keeps at most
/// `MAX_BYTES`, evicting the least recently written entries first.
pub fn keep(kind: &str, text: &str, bytes: &[u8]) {
    let Some(path) = image_path(kind, text) else { return };
    let mut entry = build_key().to_le_bytes().to_vec();
    entry.extend_from_slice(bytes);
    write_atomically(&path, &entry);
    if let Some(dir) = path.parent() {
        evict(dir);
    }
}

/// The bytes of the image of `text` when it was written by this build (the key matches), if any.
fn read_image(kind: &str, text: &str) -> Option<Vec<u8>> {
    let mut bytes = read_temp(image_path(kind, text)?)?;
    if bytes.len() < 8 {
        return None;
    }
    let key = u64::from_le_bytes(bytes[..8].try_into().expect("8 bytes"));
    if key != build_key() {
        return None;
    }
    bytes.copy_within(8.., 0);
    bytes.truncate(bytes.len() - 8);
    Some(bytes)
}

/// A file's bytes in a temporary buffer that stays out of the image arena: image files are only
/// read while decoding a prototype and dropped before the snapshot, so allocating them from the
/// arena would leave their rounded blocks in the image's high-water mark.
/// Buffers larger than the thread pool's classes allocate from `System`; their layout matches
/// `Vec<u8>`'s (alignment 1, capacity = length), so the global allocator's fallback frees them.
fn read_temp(path: PathBuf) -> Option<Vec<u8>> {
    use std::alloc::GlobalAlloc;
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
    if len == 0 {
        return Some(Vec::new());
    }
    // Small files stay in the ordinary allocator, whose fallback classes own their layout.
    if len <= 512 {
        let mut bytes = vec![0; len];
        file.read_exact(&mut bytes).ok()?;
        return Some(bytes);
    }
    let layout = std::alloc::Layout::array::<u8>(len).ok()?;
    // SAFETY: a nonzero byte layout; the block is handed to a `Vec` of its exact capacity and
    // released through the global allocator (whose fallback is `System` for blocks this large).
    let p = unsafe { std::alloc::System.alloc(layout) };
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` is a fresh block of `len` bytes, alignment 1, and every byte is initialized by
    // `read_exact` before the Vec is dropped.
    let mut bytes = unsafe { Vec::from_raw_parts(p, len, len) };
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// Where the image of `text` lives: beside the executable, named by its kind and the text's
/// 64-bit hash and length. One entry per text, overwritten when the build changes.
fn image_path(kind: &str, text: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = format!("{kind}-{:016x}-{}.img", fnv64(&[text.as_bytes()]), text.len());
    Some(exe.parent()?.join(IMAGES).join(name))
}

/// The key of the images this build reads and writes: the formats they are written in and the
/// generated code that reads and writes them, by their stamps (which hash their inputs). The
/// QuenchCode texts an image is made from are keyed by their own content (`image_path`), so an
/// image is current exactly while its texts and this key are.
fn build_key() -> u64 {
    static KEY: OnceLock<u64> = OnceLock::new();
    *KEY.get_or_init(|| {
        let stamp = |text: &'static str| text.lines().nth(1).unwrap_or_default().as_bytes();
        fnv64(&[
            include_bytes!("../proto.rs"),
            include_bytes!("image.rs"),
            include_bytes!("../vm/ops.rs"),
            stamp(include_str!("../vm/ops_gen.rs")),
            stamp(include_str!("../vm/prims_gen.rs")),
            stamp(include_str!("native/emit.rs")),
            stamp(include_str!("native/forms.rs")),
            stamp(include_str!("native/luagen.rs")),
            stamp(include_str!("native/luaparse.rs")),
            stamp(include_str!("native/stdlib.rs")),
            stamp(include_str!("native/values.rs")),
        ])
    })
}

/// FNV-1a over the parts, each followed by a separator.
pub(crate) fn fnv64(parts: &[&[u8]]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for &b in part.iter().chain(&[0xff]) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    hash
}

/// The most bytes the image directory keeps.
const MAX_BYTES: u64 = 256 << 20;

/// Removes the oldest entries of `dir` until its images total at most `MAX_BYTES`.
fn evict(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= MAX_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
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
    vm.truncate_blocks(mark);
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

