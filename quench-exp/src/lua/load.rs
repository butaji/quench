//! Loading Lua source: the Rust parser makes the tree, the compiler in QuenchCode (qc/lua-*.qc,
//! qc/lua.qc) makes the prototype, the VM makes the closure.

use crate::qc::compile::compile_chunk;
use crate::qc::primitives::{self, take_proto};
use crate::qc::reader::read_all;
use crate::value::Value;
use crate::vm::Vm;

/// The compiler's sources, in load order: loading them evaluates to `lua-compile`.
pub const COMPILER: [&str; 3] = [
    include_str!("../../qc/lua-scope.qc"),
    include_str!("../../qc/lua-expr.qc"),
    include_str!("../../qc/lua.qc"),
];

/// Compiles the compiler with the bootstrap and runs its chunk: the `lua-compile` function, kept
/// in the registry (its index returned) so collections keep it.
pub fn install(vm: &mut Vm) -> Result<usize, String> {
    primitives::register(vm);
    let mut forms = Vec::new();
    for src in COMPILER {
        forms.extend(read_all(src.as_bytes())?);
    }
    let proto = compile_chunk(vm, &forms, "lua compiler")?;
    let chunk = vm.load(Box::new(proto));
    let compile = vm.call(chunk, &[]).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    vm.registry.push(compile.first().copied().unwrap_or(Value::NIL));
    Ok(vm.registry.len() - 1)
}

/// Lua source to a closure, through the compiler at `vm.registry[compiler]`: the closure or the
/// error value (Lua's message).
pub fn load(vm: &mut Vm, compiler: usize, src: &[u8], chunkname: &str) -> Result<Value, Value> {
    let tree = super::parse(src, chunkname).map_err(|e| vm.string(e.as_bytes()))?;
    let tree = vm.from_tree(&tree);
    let name = vm.string(chunkname.as_bytes());
    let handle = vm.call(vm.registry[compiler], &[tree, name])?;
    let proto = take_proto(vm, handle.first().copied().unwrap_or(Value::NIL))
        .ok_or_else(|| vm.string(b"lua compiler: no prototype"))?;
    Ok(vm.load(Box::new(proto)))
}
