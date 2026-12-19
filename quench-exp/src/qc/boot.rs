//! Starting the QuenchCode programs the binary carries (natively compiled, see `native`) and
//! compiling QuenchCode through a compiler: running a chunk, and taking its prototype back.

use crate::block::Ref;
use crate::proto::Proto;
use crate::qc::compile::compile_chunk;
use crate::qc::primitives::take_proto;
use crate::qc::reader::{read_all, read_data};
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

/// QuenchCode `src` compiled by the bootstrap compiler (`compile`), its quoted data in the VM's
/// store.
pub fn bootstrap(vm: &mut Vm, src: &[u8], name: &str) -> Result<Proto, String> {
    vm.with_blocks(|vm, b| {
        let forms = read_all(b, src)?;
        compile_chunk(vm, b, forms, name)
    })
}

/// QuenchCode `src` compiled by the QuenchCode compiler `qc` (see `compiler`).
pub fn compile(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    let data = source(vm, src)?;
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
