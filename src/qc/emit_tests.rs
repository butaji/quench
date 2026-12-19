//! The QuenchCode compiler (qc/qc-emit.qc) against the bootstrap Block compiler (src/qc/compile): on
//! every chunk either compiles, the two prototypes are the same, field for field: the same name,
//! ops, constants (by value), nested prototypes, upvalue descriptors, lines, notes and names.

use std::fmt::Debug;

use crate::block::Ref;
use crate::laws;
use crate::proto::Proto;
use crate::qc::boot;
use crate::qc::compile::{compile_expanded, expand_chunk};
use crate::qc::mix::lua_cost::{AWFY_DIR, lua_vm, native_compiler, stems};
use crate::qc::mix::project;
use crate::qc::native::STDLIB_FILES;
use crate::qc::primitives;
use crate::qc::reader::read_all;
use crate::qc::residual;
use crate::vm::Vm;

/// The first position where `a` and `b` differ, described.
fn first_diff<T: PartialEq + Debug>(what: &str, a: &[T], b: &[T]) -> Option<String> {
    if a.len() != b.len() {
        return Some(format!("{what}: {} vs {} entries", a.len(), b.len()));
    }
    a.iter().zip(b).position(|(x, y)| x != y).map(|i| format!("{what}[{i}]: {:?} vs {:?}", a[i], b[i]))
}

/// Whether the prototypes `a` (the bootstrap's) and `b` (the QuenchCode compiler's) are the same,
/// described by the first difference.
pub fn same(a: &Proto, b: &Proto) -> Result<(), String> {
    let scalar = [
        ("name", a.name != b.name),
        ("source", a.source != b.source),
        ("params", a.params != b.params),
        ("vararg", a.vararg != b.vararg),
        ("regs", a.regs != b.regs),
        ("sites", a.sites != b.sites),
        ("names", a.names != b.names),
    ];
    if let Some((what, _)) = scalar.iter().find(|(_, differ)| *differ) {
        return Err(format!("{}: {what} differs ({:?} vs {:?})", a.name, field(a, what), field(b, what)));
    }
    let consts: Vec<u64> = a.consts.iter().map(|v| v.0).collect();
    let consts_b: Vec<u64> = b.consts.iter().map(|v| v.0).collect();
    let diffs = [
        first_diff("code", &a.code, &b.code),
        first_diff("consts", &consts, &consts_b),
        first_diff("upvals", &a.upvals, &b.upvals),
        first_diff("lines", &a.lines, &b.lines),
        first_diff("notes", &a.notes, &b.notes),
        first_diff("protos", &a.protos.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), &b.protos.iter().map(|p| p.name.clone()).collect::<Vec<_>>()),
    ];
    if let Some(d) = diffs.into_iter().flatten().next() {
        return Err(format!("{}: {d}", a.name));
    }
    a.protos.iter().zip(&b.protos).try_for_each(|(x, y)| same(x, y))
}

/// The value of `name` of `p`, shown.
fn field(p: &Proto, what: &str) -> String {
    match what {
        "name" => p.name.clone(),
        "source" => p.source.clone(),
        "params" => p.params.to_string(),
        "vararg" => p.vararg.to_string(),
        "regs" => p.regs.to_string(),
        "sites" => p.sites.to_string(),
        _ => p.names.clone(),
    }
}

/// The chunk of forms `forms` (a list in the VM's store), compiled by the bootstrap compiler and by
/// the QuenchCode one: the same prototype, or both fail.
pub fn check_forms(vm: &mut Vm, forms: Ref, name: &str) -> Result<(), String> {
    let expanded = vm.with_blocks(|_, b| expand_chunk(b, forms))?;
    let direct = vm.with_blocks(|vm, b| compile_expanded(vm, b, expanded, name));
    let emitted = boot::emit_expanded(vm, expanded, name);
    match (direct, emitted) {
        (Ok(a), Ok(b)) => same(&a, &b).map_err(|d| format!("{name}: {d}")),
        (Err(_), Err(_)) => Ok(()),
        (Ok(_), Err(e)) => Err(format!("{name}: the QuenchCode compiler fails where the bootstrap compiles: {e}")),
        (Err(e), Ok(_)) => Err(format!("{name}: the bootstrap compiler fails where the QuenchCode one compiles: {e}")),
    }
}

/// The QuenchCode text `src`, read into a fresh VM and checked.
pub fn check_source(src: &str, name: &str) -> Result<(), String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    let forms = read_all(&mut vm.blocks, src.as_bytes())?;
    vm.adopt_syms();
    check_forms(&mut vm, forms, name)
}

/// The QuenchCode files of `dir` (not its subdirectories), read and checked.
fn check_dir(dir: &str) -> Result<usize, String> {
    let mut paths: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    paths.sort();
    for p in &paths {
        let text = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        check_source(&text, &p.display().to_string())?;
    }
    Ok(paths.len())
}

/// The Lua compiler's residual of each AWFY program (the generated compiler's output, as the cost
/// law measures it), compiled both ways.
fn check_awfy() -> Result<usize, String> {
    let names = stems(AWFY_DIR);
    for name in &names {
        let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).map_err(|e| e.to_string())?;
        let mut vm = lua_vm(b"1");
        vm.rooted(|vm, roots| -> Result<(), String> {
            let chunk = crate::lua::load::source(vm, &src, name)?;
            let chunk = roots.push(vm, chunk);
            let f = native_compiler(vm, roots);
            let residual = project::generate(vm, roots, f, chunk, "lua")?;
            let residual = roots.push(vm, residual);
            let forms = vm.with_blocks(|vm, b| residual::chunk(vm, b, residual));
            check_forms(vm, forms, name)
        })?;
    }
    Ok(names.len())
}

laws! {

/// The QuenchCode compiler makes the bootstrap compiler's prototype of every standard library file
/// (qc/lib/*.qc), byte for byte.
#[law]
fn emit_is_bootstrap_on_the_stdlib() {
    for (path, text) in STDLIB_FILES {
        check_source(text, path).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The same for every QuenchCode source in qc/ and the two test programs of src/qc.
#[law]
fn emit_is_bootstrap_on_the_qc_sources() {
    let n = check_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/qc")).unwrap_or_else(|e| panic!("{e}"));
    let g = check_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/qc/gen")).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("qc/: {n} sources, qc/gen/: {g}");
    for path in ["src/qc/forms.qc", "src/qc/values.qc"] {
        let text = std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        check_source(&text, path).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// The same for the Lua compiler's residual of each AWFY program.
#[law]
fn emit_is_bootstrap_on_the_awfy_residuals() {
    let n = check_awfy().unwrap_or_else(|e| panic!("{e}"));
    eprintln!("awfy: {n} residuals");
}

}

