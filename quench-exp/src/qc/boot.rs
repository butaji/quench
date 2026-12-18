//! Loading the QuenchCode programs the binary carries (qc.qc, lua.qc) from the image build.rs
//! embedded, with no QuenchCode parsing; and compiling QuenchCode through a loaded compiler.

use crate::proto::Proto;
use crate::qc::primitives::take_proto;
use crate::qc::reader::read_all;
use crate::qc::vm_heap::source_data;
use crate::qc::image;
use crate::tree::Tree;
use crate::value::Value;
use crate::vm::Vm;

include!(concat!(env!("OUT_DIR"), "/qc_images.rs"));

fn error(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// The prototype of program `name`'s chunk.
pub fn program(vm: &mut Vm, name: &str) -> Result<Proto, String> {
    let &(_, bytes) = IMAGES.iter().find(|(n, _)| *n == name).ok_or_else(|| format!("qc: no image of {name}"))?;
    image::read(vm, bytes)
}

/// Runs a chunk: its results.
pub fn run(vm: &mut Vm, p: Proto) -> Result<Vec<Value>, String> {
    let f = vm.load(Box::new(p));
    vm.call(f, &[]).map_err(|e| error(vm, e))
}

/// The compile function a compiler chunk (qc.qc, lua.qc) returns.
pub fn compiler(vm: &mut Vm, name: &str) -> Result<Value, String> {
    let p = program(vm, name)?;
    let f = run(vm, p)?.first().copied().ok_or_else(|| format!("qc: {name} returned no compiler"))?;
    vm.registry.push(f);
    Ok(f)
}

/// QuenchCode `src` compiled by the QuenchCode compiler `qc` (a `compiler("qc")`).
pub fn compile(vm: &mut Vm, qc: Value, src: &[u8], name: &str) -> Result<Proto, String> {
    let forms = read_all(src)?;
    let data = vm.from_tree(&Tree::List(forms.iter().map(source_data).collect()));
    let name = vm.string(name.as_bytes());
    let handle = vm.call(qc, &[data, name]).map_err(|e| error(vm, e))?;
    handle.first().and_then(|&h| take_proto(vm, h)).ok_or_else(|| "qc: the compiler returned no prototype".into())
}
