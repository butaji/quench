//! mix, the partial evaluator for QuenchCode written in QuenchCode (qc/mix-*.qc), and the
//! Futamura projections it makes: driving it from Rust, QuenchCode source as its data, and its
//! residual programs compiled by qc.qc.

use crate::proto::Proto;
use crate::qc::compile::compile_chunk;
use crate::qc::primitives::{self, take_proto};
use crate::qc::reader::{self, read_all};
use crate::qc::vm_heap::source_data;
use crate::qc::{boot, mixrt};
use crate::tree::Tree;
use crate::value::Value;
use crate::vm::Vm;

/// mix's sources in load order: the specializer with its folding of facts and the recursion scheme (a subject
/// program), the resolution of subject programs to core terms, and the binding-time analysis with the `mix` entry.
pub const MIX: [&str; 3] = [
    concat!(
        include_str!("../../qc/mix-spec.qc"),
        include_str!("../../qc/mix-fold.qc"),
        include_str!("../../qc/mix-values.qc"),
        include_str!("../../qc/mix-cells.qc"),
        include_str!("../../qc/fold.qc")
    ),
    include_str!("../../qc/mix-resolve.qc"),
    include_str!("../../qc/mix-bta.qc"),
];
/// The specializer alone: the subject program of the second and third projections.
pub const SPEC: &str = MIX[0];
/// What a subject program running unspecialized needs beyond QuenchCode (cells).
pub const PRELUDE: &str = include_str!("../../qc/mix-prelude.qc");
/// The source-level Block grammar (`block-program?`).
pub const BLOCK: &str = include_str!("../../qc/block.qc");

pub fn shown(vm: &mut Vm, e: Value) -> String {
    String::from_utf8_lossy(&vm.print_value(e)).into_owned()
}

/// A VM with the compiler primitives, mix's runtime, mix and qc.qc: qc.qc's compile function.
pub fn vm_with_mix() -> Result<(Vm, Value), String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    mixrt::register(&mut vm);
    let qc = boot::compiler(&mut vm)?;
    load_source(&mut vm, &MIX.concat(), "mix")?;
    load_source(&mut vm, PRELUDE, "mix-prelude")?;
    load_source(&mut vm, BLOCK, "block")?;
    Ok((vm, qc))
}

/// Runs QuenchCode source through the bootstrap compiler: its chunk's value.
pub fn load_source(vm: &mut Vm, src: &str, name: &str) -> Result<Value, String> {
    let proto = compile_chunk(vm, &read_all(src.as_bytes())?, name)?;
    let f = vm.load(Box::new(proto));
    let r = vm.call(f, &[]).map_err(|e| shown(vm, e))?;
    Ok(r.first().copied().unwrap_or(Value::NIL))
}

/// QuenchCode source as compiler data (symbols strings, literals quoted), rooted.
pub fn data(vm: &mut Vm, src: &str) -> Result<Value, String> {
    let forms = read_all(src.as_bytes())?;
    let d = vm.from_tree(&Tree::List(forms.iter().map(source_data).collect()));
    vm.registry.push(d);
    Ok(d)
}

/// Calls global function `name`.
pub fn call(vm: &mut Vm, name: &str, args: &[Value]) -> Result<Value, String> {
    let f = vm.get_global(name);
    let r = vm.call(f, args).map_err(|e| shown(vm, e))?;
    Ok(r.first().copied().unwrap_or(Value::NIL))
}

/// A list of values as an array table.
pub fn list(vm: &mut Vm, items: &[Value]) -> Value {
    let t = vm.table();
    for (i, &v) in items.iter().enumerate() {
        vm.set(t, Value::int(i as i64 + 1), v).expect("an integer key");
    }
    t
}

/// Program data (as mix makes it) compiled by qc.qc: the chunk's prototype.
pub fn compile_data(vm: &mut Vm, qc: Value, program: Value, name: &str) -> Result<Proto, String> {
    let name = vm.string(name.as_bytes());
    let h = vm.call(qc, &[program, name]).map_err(|e| shown(vm, e))?;
    h.first().and_then(|&h| take_proto(vm, h)).ok_or_else(|| "mix: qc.qc returned no prototype".into())
}

/// Program data compiled by the bootstrap compiler, which has every QuenchCode form (qc.qc is
/// frozen before multiple values): the chunk's prototype.
pub fn compile_residual(vm: &mut Vm, program: Value, name: &str) -> Result<Proto, String> {
    let forms: Vec<Tree> = vm.items(program).into_iter().map(|f| tree(vm, f)).collect();
    compile_chunk(vm, &forms, name)
}

/// Program data as QuenchCode text: a string is a symbol, `(quote "s")` a string literal.
pub fn text(vm: &mut Vm, program: Value) -> String {
    let mut out = String::new();
    for form in vm.items(program) {
        reader::write(&tree(vm, form), &mut out);
        out.push('\n');
    }
    out
}

fn tree(vm: &mut Vm, v: Value) -> Tree {
    if let Some(s) = vm.str_bytes(v) {
        return crate::qc::reader::atom(&String::from_utf8_lossy(s));
    }
    if crate::qc::vm_heap::kind(v) != "table" {
        return crate::qc::heap::Heap::tree(vm, v).unwrap_or_else(|| atom(v));
    }
    let items = vm.items(v);
    let quoted = items.len() == 2 && vm.str_bytes(items[0]) == Some(b"quote");
    match vm.str_bytes(items.get(1).copied().unwrap_or(Value::NIL)) {
        Some(s) if quoted => Tree::Str(s.to_vec()),
        _ => Tree::List(items.into_iter().map(|x| tree(vm, x)).collect()),
    }
}

fn atom(v: Value) -> Tree {
    if v.is_int() {
        Tree::Int(v.as_int())
    } else if v.is_float() {
        Tree::Float(v.as_float())
    } else if v == Value::TRUE || v == Value::FALSE {
        Tree::Bool(v == Value::TRUE)
    } else {
        Tree::Nil
    }
}

/// Instructions of a prototype and its nested ones.
pub fn instructions(p: &Proto) -> usize {
    p.code.len() + p.protos.iter().map(|c| instructions(c)).sum::<usize>()
}

pub mod project;
/// mix's laws: the projections on QuenchCode's own interpreter (`qx laws`, `cargo test mix`).
pub mod tests;
#[cfg(test)]
mod lua_tests;
