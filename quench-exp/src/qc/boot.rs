//! Starting the QuenchCode programs the binary carries (natively compiled, see `native`) and
//! compiling QuenchCode through a compiler: running a chunk, and taking its prototype back.

use crate::proto::Proto;
use crate::qc::primitives::take_proto;
use crate::qc::reader::read_all;
use crate::qc::vm_heap::source_data;
use crate::tree::Tree;
use crate::value::Value;
use crate::vm::Vm;

fn error(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// Runs a chunk: its results.
pub fn run(vm: &mut Vm, p: Proto) -> Result<Vec<Value>, String> {
    let f = vm.load(Box::new(p));
    vm.call(f, &[]).map_err(|e| error(vm, e))
}

/// The QuenchCode compiler (qc.qc, native), installed on `vm`: its compile function, rooted.
pub fn compiler(vm: &mut Vm) -> Result<Value, String> {
    let f = crate::qc::native::qc::install(vm).map_err(|e| error(vm, e))?;
    vm.registry.push(f);
    Ok(f)
}

/// QuenchCode `src` compiled by the QuenchCode compiler `qc` (see `compiler`).
pub fn compile(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    let forms = read_all(src)?;
    let data = vm.from_tree(&Tree::List(forms.iter().map(source_data).collect()));
    let name = vm.string(name.as_bytes());
    let handle = vm.call(qc, &[data, name]).map_err(|e| error(vm, e))?;
    handle.first().and_then(|&h| take_proto(vm, h)).ok_or_else(|| "qc: the compiler returned no prototype".into())
}

/// The Lua compiler of the QuenchCode `src` (the `qc/lua-*.qc` sources, concatenated), compiled by
/// `qc` and run: its `lua-compile` function.
pub fn lua_compiler(vm: &mut Vm, qc: Value, src: &str) -> Result<Value, String> {
    let proto = compile(vm, qc, src.as_bytes(), "lua-compiler")?;
    run(vm, proto)?.first().copied().ok_or_else(|| "lua compiler: no value".into())
}
