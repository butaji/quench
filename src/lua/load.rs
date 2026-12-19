//! Loading Lua source: the Rust parser makes the tree in the VM's Block store, the compiler in QuenchCode (qc/lua-*.qc,
//! qc/lua.qc, compiled ahead of time by `qc::native`) makes the prototype, the VM makes the closure.

use crate::proto::Proto;
use crate::qc::primitives::{self, take_proto};
use crate::value::Value;
use crate::vm::{Args, Vm};

/// The global holding the compiler: hyphenated, so no Lua name reaches it.
const COMPILE: &str = "lua-compile";

/// Installs the native compiler and keeps the `lua-compile` function it yields as a global;
/// registers Lua's `load` over it.
pub fn install(vm: &mut Vm) -> Result<(), String> {
    primitives::register(vm);
    let compile = crate::qc::native::lua::install(vm).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    install_compiler(vm, compile);
    Ok(())
}

/// The VM a Lua runtime starts with: the libraries open and the Lua compiler of `sources` (the
/// `qc/lua-*.qc` text) installed. When `sources` are the ones this binary was compiled from, that
/// compiler is the native one; otherwise it is compiled from them and runs as bytecode.
pub fn startup(sources: &str) -> Result<Vm, String> {
    let mut vm = Vm::new();
    if sources == crate::qc::native::LUA_TEXT {
        install(&mut vm)?;
        return Ok(vm);
    }
    primitives::register(&mut vm);
    let compile = vm.rooted(|vm, r| {
        let qc = crate::qc::boot::compiler(vm, r)?;
        crate::qc::boot::lua_compiler(vm, qc, sources)
    })?;
    install_compiler(&mut vm, compile);
    Ok(vm)
}

/// Makes `compile`, a `lua-compile` function however it was built, the VM's Lua compiler.
pub fn install_compiler(vm: &mut Vm, compile: Value) {
    vm.set_global(COMPILE, compile);
    vm.register_native("load", load_native);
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
    let handle = run_compiler(vm, src, chunkname);
    vm.blocks.truncate(mark);
    take_proto(vm, handle?.first().copied().unwrap_or(Value::NIL)).ok_or_else(|| vm.string(b"lua compiler: no prototype"))
}

/// Parses `src` into the VM's Block store and runs the compiler on the tree: the compiler's
/// results. The tree lives only until the caller truncates the store.
fn run_compiler(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Vec<Value>, Value> {
    let tree = source(vm, src, chunkname).map_err(|e| vm.string(e.as_bytes()))?;
    let name = vm.string(chunkname.as_bytes());
    let compile = vm.get_global(COMPILE);
    vm.call(compile, &[tree, name])
}

/// Lua source parsed into the VM's Block store: the chunk's tree as a value.
pub fn source(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Value, String> {
    let tree = super::parse(&mut vm.blocks, src, chunkname)?;
    vm.adopt_syms();
    Ok(vm.block_value(tree))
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
