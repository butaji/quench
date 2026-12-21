//! Loading Lua source: the QuenchCode parser makes the tree, a table value (qc/lua-grammar.qc); the generated Lua
//! compiler (qc/gen/lua-compiler.qc, the second projection of lua-interp, natively compiled as
//! `qc::native::luagen`) makes the residual program; the bootstrap compiles that to the prototype,
//! and the VM makes the closure.

use crate::block::Atom;
use crate::proto::Proto;
use crate::qc::mix::{project, shown};
use crate::qc::primitives;
use crate::qc::boot;
use crate::value::Value;
use crate::vm::{Args, Vm};

/// The global holding the generating function of Lua chunks: hyphenated, so no Lua name reaches it.
const GENERATE: &str = "lua-generate";
/// The prefix of the residual program's names.
const PREFIX: &str = "lua";

/// Installs the native Lua compiler and registers Lua's `load` over the libraries'.
pub fn install(vm: &mut Vm) -> Result<(), String> {
    primitives::register(vm);
    let f = native_generator(vm)?;
    install_generator(vm, f);
    Ok(())
}

/// The generated Lua compiler, natively compiled: its generating function.
fn native_generator(vm: &mut Vm) -> Result<Value, String> {
    crate::qc::native::luagen::install(vm).map_err(|e| shown(vm, e))
}

/// The VM's generating function of Lua chunks (installed by `install` or `startup`).
pub fn generator(vm: &mut Vm) -> Value {
    vm.get_global(GENERATE)
}

/// Makes `f`, a generating function of Lua chunks however it was built, the VM's Lua compiler;
/// registers Lua's `load` over the libraries'.
pub(crate) fn install_generator(vm: &mut Vm, f: Value) {
    // SAFETY: internal setup provides a generator built by or loaded into `vm`.
    unsafe { install_generator_unchecked(vm, f) }
}

/// Installs a raw generating function for Lua chunks and registers Lua's `load`.
///
/// # Safety
/// `f` must be a live function Value owned by `vm` and remain rooted while installed. Calling it
/// must only use and return Values owned by the invoking VM.
pub unsafe fn install_generator_unchecked(vm: &mut Vm, f: Value) {
    vm.set_global(GENERATE, f);
    vm.register_native("load", load_native);
}

/// The generating function of the generated Lua compiler whose text is `text`: the natively
/// compiled one when `text` is the text this binary was built from (`native::GEN_TEXT`), else
/// `text` compiled by the QuenchCode compiler `qc` and run.
pub(crate) fn generator_of(vm: &mut Vm, qc: Value, text: &str) -> Result<Value, String> {
    // SAFETY: all internal callers pass this VM's rooted QuenchCode compiler.
    unsafe { generator_of_unchecked(vm, qc, text) }
}

/// Creates a Lua generating function using a raw QuenchCode compiler Value.
///
/// # Safety
/// `qc` must be a live function Value owned by `vm`; values returned by it must also belong to
/// `vm` and obey its rooting rules.
pub unsafe fn generator_of_unchecked(vm: &mut Vm, qc: Value, text: &str) -> Result<Value, String> {
    if text == crate::qc::native::GEN_TEXT {
        return native_generator(vm);
    }
    let proto = boot::compile(vm, qc, text.as_bytes(), "lua-generator")?;
    boot::run(vm, proto)?.first().copied().ok_or_else(|| "lua compiler: no generating function".into())
}

/// The VM a Lua runtime starts with: the libraries open and the generated Lua compiler of `text`
/// (see `generator_of`) installed.
pub fn startup(text: &str) -> Result<Vm, String> {
    let mut vm = Vm::new();
    if text == crate::qc::native::GEN_TEXT {
        install(&mut vm)?;
        return Ok(vm);
    }
    primitives::register(&mut vm);
    let f = vm.rooted(|vm, r| {
        let qc = boot::compiler(vm, r)?;
        generator_of(vm, qc, text)
    })?;
    install_generator(&mut vm, f);
    Ok(vm)
}

/// Runs the Lua script `args[0]` as `lua5.4 script args...` does, once `install`ed.
pub fn run_script<A: AsRef<[u8]>>(vm: &mut Vm, args: &[A]) -> Result<(), String> {
    let script = args.first().ok_or("usage: script.lua [args...]")?.as_ref();
    let name = String::from_utf8_lossy(script);
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(script);
    let src = std::fs::read(path).map_err(|e| format!("cannot open {name}: {e}"))?;
    set_arg(vm, args);
    let shown = |vm: &mut Vm, e| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    let f = load(vm, &src, &name).map_err(|e| shown(vm, e))?;
    vm.call(f, &[]).map(drop).map_err(|e| shown(vm, e))
}

/// The global `arg`: the script at 0 and its arguments after it.
pub fn set_arg<A: AsRef<[u8]>>(vm: &mut Vm, args: &[A]) {
    let arg = vm.table();
    for (i, a) in args.iter().enumerate() {
        let s = vm.string(a.as_ref());
        vm.set(arg, Value::int(i as i64), s).expect("an integer key");
    }
    vm.set_global("arg", arg);
}

/// Lua source to a closure: the closure or the error value (Lua's message). `chunkname` is the
/// name messages show.
pub fn load(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Value, Value> {
    let proto = compile(vm, src, chunkname)?;
    // The tree and the compiler's working data are dead now: free them before the code runs.
    vm.collect_soon();
    Ok(vm.load(Box::new(proto)))
}

/// Lua source to its prototype, before the VM makes a closure of it.
pub fn compile(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Proto, Value> {
    let mark = vm.blocks.mark();
    let proto = translate(vm, src, chunkname);
    vm.truncate_blocks(mark);
    proto
}

/// Lua source's tree through the generated compiler's residual program to the prototype. The
/// residual's Blocks live only until the caller truncates the store.
fn translate(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Proto, Value> {
    vm.rooted(|vm, r| {
        let tree = source(vm, src, chunkname).map_err(|e| vm.string(e.as_bytes()))?;
        let tree = r.push(vm, tree);
        let generate = vm.get_global(GENERATE);
        let residual = project::generate(vm, r, generate, tree, PREFIX).map_err(|e| vm.string(e.as_bytes()))?;
        if let Some(msg) = refusal(vm, residual) {
            return Err(vm.string(&msg));
        }
        boot::residual(vm, residual, chunkname).map_err(|e| vm.string(e.as_bytes()))
    })
}

/// The message of a chunk lua-interp refuses. Its static pass finds Lua's compile-time errors, and
/// the residual of a refused chunk is the refusal alone, `(fail "message")`: a load error, not a
/// run-time one (a mix residual of `fail` runs when the chunk does).
fn refusal(vm: &mut Vm, residual: Value) -> Option<Vec<u8>> {
    vm.with_blocks(|vm, b| {
        let forms = crate::qc::residual::chunk(vm, b, residual);
        let [form] = b.items(forms.payload()) else { return None };
        match b.form(*form)? {
            ("fail", [msg]) => match b.atom(b.quoted(*msg).unwrap_or(*msg)) {
                Atom::Str(s) => Some(s.to_vec()),
                _ => None,
            },
            _ => None,
        }
    })
}

/// Lua source parsed by the QuenchCode parser (qc/lua-grammar.qc, natively compiled): the chunk's
/// tree as a value, or the error message.
pub fn source(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Value, String> {
    let entry = crate::qc::native::luaparse::install(vm).map_err(|e| shown(vm, e))?;
    let text = vm.string(src);
    let name = vm.string(chunkname.as_bytes());
    let tree = vm.call(entry, &[text, name]).map_err(|e| shown(vm, e))?;
    Ok(tree.first().copied().unwrap_or(Value::NIL))
}

/// `luaO_chunkid`'s budget for a chunk's display name (LUA_IDSIZE, its terminator included).
const ID_SIZE: usize = 60;
const STRING_PRE: &str = "[string \"";
const STRING_POST: &str = "\"]";
const ELLIPSIS: &str = "...";

/// The name messages show for a chunk named `name` (`luaO_chunkid`): `=x` and `@x` show `x`, a
/// source string shows `[string "its first line"]`, shortened to fit.
pub fn chunk_id(name: &[u8]) -> String {
    if let [b'=' | b'@', rest @ ..] = name {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let room = ID_SIZE - STRING_PRE.len() - ELLIPSIS.len() - STRING_POST.len() - 1;
    let line = name.split(|&b| b == b'\n').next().unwrap_or_default();
    let whole = line.len() == name.len() && name.len() < room;
    let shown = String::from_utf8_lossy(&line[..line.len().min(room)]);
    let dots = if whole { "" } else { ELLIPSIS };
    format!("{STRING_PRE}{shown}{dots}{STRING_POST}")
}

/// Lua's `load(chunk [, chunkname])` for a string chunk: the function, or nil and the message.
pub(crate) fn load_native(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let chunk = vm.arg(a, 0);
    let Some(src) = vm.str_bytes(chunk).map(<[u8]>::to_vec) else {
        let msg = vm.string(b"load: only string chunks are supported");
        return Err(msg);
    };
    let name = vm.arg(a, 1);
    let name = vm.str_bytes(name).map_or_else(|| chunk_id(&src), chunk_id);
    match load(vm, &src, &name) {
        Ok(f) => Ok(vm.ret(a, &[f])),
        Err(e) => Ok(vm.ret(a, &[Value::NIL, e])),
    }
}
