//! Loading Lua source: the Rust parser makes the tree, the compiler in QuenchCode (qc/lua-*.qc,
//! qc/lua.qc) makes the prototype, the VM makes the closure.

use crate::qc::compile::compile_chunk;
use crate::qc::primitives::{self, take_proto};
use crate::qc::reader::read_all;
use crate::value::Value;
use crate::vm::{Args, Vm};

/// The compiler's sources, in load order: loading them evaluates to `lua-compile`.
pub const COMPILER: [&str; 3] = [
    include_str!("../../qc/lua-scope.qc"),
    include_str!("../../qc/lua-expr.qc"),
    include_str!("../../qc/lua.qc"),
];

/// The global holding the compiler: hyphenated, so no Lua name reaches it.
const COMPILE: &str = "lua-compile";

/// Compiles the compiler with the bootstrap, runs its chunk and keeps the `lua-compile` function
/// it yields as a global; registers Lua's `load` over it.
pub fn install(vm: &mut Vm) -> Result<(), String> {
    primitives::register(vm);
    let mut forms = Vec::new();
    for src in COMPILER {
        forms.extend(read_all(src.as_bytes())?);
    }
    let proto = compile_chunk(vm, &forms, "lua compiler")?;
    let chunk = vm.load(Box::new(proto));
    let compile = vm.call(chunk, &[]).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    vm.set_global(COMPILE, compile.first().copied().unwrap_or(Value::NIL));
    vm.register_native("load", load_native);
    Ok(())
}

/// Lua source to a closure: the closure or the error value (Lua's message). `chunkname` is the
/// name messages show.
pub fn load(vm: &mut Vm, src: &[u8], chunkname: &str) -> Result<Value, Value> {
    let tree = super::parse(src, chunkname).map_err(|e| vm.string(e.as_bytes()))?;
    let tree = vm.from_tree(&tree);
    let name = vm.string(chunkname.as_bytes());
    let compile = vm.get_global(COMPILE);
    let handle = vm.call(compile, &[tree, name])?;
    let proto = take_proto(vm, handle.first().copied().unwrap_or(Value::NIL))
        .ok_or_else(|| vm.string(b"lua compiler: no prototype"))?;
    Ok(vm.load(Box::new(proto)))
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
fn load_native(vm: &mut Vm, a: Args) -> Result<usize, Value> {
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
