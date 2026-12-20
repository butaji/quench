//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` consumed by `qc/js-interp.qc`.

use oxc_allocator::Allocator;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Blocks, Ref};
use crate::qc::boot;
use crate::value::Value;
use crate::vm::Vm;

mod lower;
mod lower_expr;
mod re;
mod re_fast;
mod re_fast_api;
pub mod sab;
pub mod rt;
pub use rt::open;
use lower::Lower;

const ES_PRIM: (&str, &str) = ("qc/es-prim.qc", "es-prim");
const ES_RE: (&str, &str) = ("qc/es-re.qc", "es-re");

/// The engine's QuenchCode runtime in load order, each file with the chunk name it loads under.
pub const RUNTIME: [(&str, &str); 9] = [
    ES_PRIM,
    ("qc/es-rt.qc", "es-rt"),
    ("qc/es-date.qc", "es-date"),
    ("qc/es-promise.qc", "es-promise"),
    ("qc/es-collections.qc", "es-collections"),
    ("qc/es-typedarray.qc", "es-typedarray"),
    ES_RE,
    ("qc/es-temporal.qc", "es-temporal"),
    ("qc/es-intl.qc", "es-intl"),
];

pub fn sources() -> Result<Vec<(String, &'static str)>, String> {
    use crate::qc::mix::project::JS_INTERP;
    sources_for(&JS_INTERP, "js-interp")
}

/// The JS runtime plus an interpreter's source, loaded under `chunk`.
pub fn sources_for(interpreter: &crate::qc::mix::project::Interpreter, chunk: &'static str) -> Result<Vec<(String, &'static str)>, String> {
    let mut out = RUNTIME
        .iter()
        .map(|&(path, name)| Ok((crate::qc::algebra::source(path)?, name)))
        .collect::<Result<Vec<_>, String>>()?;
    out.push((crate::qc::algebra::sources(interpreter.source)?, chunk));
    Ok(out)
}

pub fn load(vm: &mut Vm, sources: &[(String, &str)]) -> Result<(), String> {
    sources.iter().try_for_each(|(text, name)| load_source(vm, text, name))?;
    crate::qc::mix::call(vm, "es-realm-reset", &[]).map(drop)
}

fn load_source(vm: &mut Vm, text: &str, name: &str) -> Result<(), String> {
    let kind = format!("js-{name}");
    let proto = boot::cached(vm, &kind, text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))
}

/// Opens the direct JS compiler in a VM whose Quench primitives and library are already installed.
/// `load` supplies the caller's source path and error formatting for each compiler source.
pub fn open_fast_compiler(
    vm: &mut Vm,
    mut load: impl FnMut(&mut Vm, &str, &str) -> Result<(), String>,
) -> Result<Value, String> {
    open(vm);
    let global = vm.globals();
    vm.set_global("_G", global);
    load(vm, ES_PRIM.0, ES_PRIM.1)?;
    load(vm, "qc/js-fast-rt.qc", "js-fast-rt")?;
    for (g, f) in [
        ("JS-FN-META", Vm::set_func_metatable as fn(&mut Vm, _)),
        ("JS-STR-META", Vm::set_string_metatable),
        ("JS-NUM-META", Vm::set_num_metatable),
    ] {
        let m = vm.get_global(g);
        f(vm, m);
    }
    load(vm, "qc/js-re.qc", "js-re")?;
    load(vm, ES_RE.0, ES_RE.1)?;
    let re_init = vm.get_global("jf-re-init-fast");
    vm.call(re_init, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))?;
    load(vm, "qc/js-decl-walk.qc", "js-decl-walk")?;
    load(vm, "qc/js-scope.qc", "js-scope")?;
    load(vm, "qc/js-compile.qc", "js-compile")?;
    Ok(global)
}

fn node(b: &mut Blocks, tag: &str, kids: &[Ref]) -> Ref {
    let mut items = Vec::with_capacity(kids.len() + 1);
    items.push(b.string(tag.as_bytes()));
    items.extend_from_slice(kids);
    b.node_of(&items)
}

#[cfg(test)]
mod tests;

pub fn parse(b: &mut Blocks, src: &str, filename: &str) -> Result<Ref, String> {
    parse_with_mode(b, src, filename, false)
}

fn fmt_diags<E: std::fmt::Display>(filename: &str, diags: &[E]) -> String {
    diags.iter().map(|e| format!("{filename}: {e}")).collect::<Vec<_>>().join("\n")
}

pub fn parse_with_mode(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
    let allocator = Allocator::default();
    let source_type = if is_module { SourceType::mjs() } else { SourceType::script() };
    let opts = ParseOptions { parse_regular_expression: true, ..ParseOptions::default() };
    let ret = Parser::new(&allocator, src, source_type).with_options(opts).parse();
    if !ret.diagnostics.is_empty() {
        return Err(fmt_diags(filename, &ret.diagnostics));
    }
    let sem = SemanticBuilder::new().with_check_syntax_error(true).build(&ret.program);
    if !sem.diagnostics.is_empty() {
        return Err(fmt_diags(filename, &sem.diagnostics));
    }
    let mut lower = Lower { b };
    let stmts = lower.stmts_with_directives(&ret.program.directives, &ret.program.body)?;
    Ok(lower.node("Script", &[stmts]))
}

pub fn source(vm: &mut Vm, src: &str, filename: &str) -> Result<Value, String> {
    source_with_mode(vm, src, filename, false)
}

pub fn source_with_mode(vm: &mut Vm, src: &str, filename: &str, is_module: bool) -> Result<Value, String> {
    let tree = parse_with_mode(&mut vm.blocks, src, filename, is_module)?;
    vm.adopt_syms();
    Ok(vm.block_value(tree))
}

