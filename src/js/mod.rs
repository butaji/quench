//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` consumed by `qc/js-interp.qc`.

use oxc_allocator::Allocator;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Blocks, Ref};
use crate::qc::{boot, mix::{self, project}};
use crate::value::Value;
use crate::vm::Vm;

mod lower;
mod lower_expr;
mod re;
mod re_fast;
mod re_fast_api;
pub mod sab;
pub mod rt;
mod tz;
mod wtf8;
pub use rt::open;
use lower::Lower;

pub(crate) const COMPILE_SOURCE: &str = "qc/js-compile.qc";
pub(crate) const SCOPE_SOURCE: &str = "qc/js-scope.qc";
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
    let mut out = RUNTIME
        .iter()
        .map(|&(path, name)| Ok((crate::qc::algebra::source(path)?, name)))
        .collect::<Result<Vec<_>, String>>()?;
    out.push((crate::qc::algebra::sources(project::JS_INTERP.source)?, "js-interp"));
    Ok(out)
}

pub fn load(vm: &mut Vm, sources: &[(String, &str)]) -> Result<(), String> {
    sources.iter().try_for_each(|(text, name)| load_source(vm, text, name, "js"))?;
    crate::qc::mix::call(vm, "es-realm-reset", &[]).map(drop)
}

fn load_source(vm: &mut Vm, text: &str, name: &str, runtime: &str) -> Result<(), String> {
    let kind = format!("{runtime}-{name}");
    let proto = boot::cached(vm, &kind, text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))
}

/// Every source used to generate the compiler or populate its startup realm.
pub fn projection_inputs() -> impl Iterator<Item = &'static str> {
    mix::mix_paths().chain([mix::BLOCK]).chain(RUNTIME.iter().map(|&(p, _)| p)).chain(project::JS_INTERP.source.iter().copied())
}

/// Finish P3 and P2 before QX switches to the image allocator. Only the
/// resulting compiler and the target runtime belong in the startup heap.
pub fn prepare_image() -> Result<impl FnOnce() -> Result<(Vm, Value), String>, String> {
    let compiler = crate::on_big_stack(|| project::compiler(&project::JS_INTERP))?;
    Ok(move || startup(&compiler.blocks))
}

fn startup(blocks: &str) -> Result<(Vm, Value), String> {
    let mut vm = Vm::new();
    crate::lib::open_all(&mut vm);
    crate::qc::primitives::register(&mut vm);
    crate::qc::mixrt::register(&mut vm);
    boot::emitter(&mut vm)?;
    open(&mut vm);
    load_source(&mut vm, &crate::qc::algebra::source(mix::PRELUDE)?, "mix-prelude", "js")?;
    load(&mut vm, &sources()?)?;
    let compiler = vm.rooted(|vm, r| project::load_blocks(vm, r, blocks, "jsc"))?;
    vm.root_forever(compiler);
    Ok((vm, compiler))
}

/// Run a script through the pinned second projection, with the same residual
/// emitter used by the JS projection laws.
///
/// # Safety
/// The compiler must be the rooted value produced by `prepare_image` for this VM.
pub unsafe fn run_projected(vm: &mut Vm, compiler: Value, src: &str, name: &str) -> Result<(), String> {
    vm.rooted(|vm, r| {
        let ast = source(vm, src, name)?;
        let ast = r.push(vm, ast);
        let program = project::generate(vm, r, compiler, ast, project::JS_INTERP.name)?;
        let proto = boot::residual(vm, program, name)?;
        boot::run(vm, proto).map(drop)
    })?;
    drain_jobs(vm)
}

/// Finish a host script after its synchronous stack has unwound.
/// Nested calls such as direct eval share the host's checkpoint.
pub fn drain_jobs(vm: &mut Vm) -> Result<(), String> {
    let drain = vm.get_global("es-drain-jobs");
    vm.call(drain, &[]).map(drop).map_err(|e| mix::shown(vm, e))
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
    for &(path, name) in &[ES_PRIM, ("qc/js-fast-rt.qc", "js-fast-rt")] {
        load(vm, path, name)?;
    }
    for (g, f) in [
        ("JS-FN-META", Vm::set_func_metatable as fn(&mut Vm, _)),
        ("JS-STR-META", Vm::set_string_metatable),
        ("JS-NUM-META", Vm::set_num_metatable),
    ] {
        let m = vm.get_global(g);
        f(vm, m);
    }
    for &(path, name) in &[("qc/js-re.qc", "js-re"), ES_RE] {
        load(vm, path, name)?;
    }
    let re_init = vm.get_global("jf-re-init-fast");
    vm.call(re_init, &[]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))?;
    for &(path, name) in &[("qc/js-decl-walk.qc", "js-decl-walk"), (SCOPE_SOURCE, "js-scope"), (COMPILE_SOURCE, "js-compile")] {
        load(vm, path, name)?;
    }
    Ok(global)
}

fn load_fast(vm: &mut Vm, path: &str, name: &str) -> Result<(), String> {
    let text = crate::qc::algebra::source(path)?;
    load_source(vm, &text, name, "js-fast").map_err(|e| format!("{path}: {e}"))
}

/// The direct compiler and its realm, shared by the CLI and projection comparisons.
pub fn fast_vm() -> Result<Vm, String> {
    crate::qc::disk::adopt()?;
    let mut vm = Vm::new();
    crate::lib::open_all(&mut vm);
    crate::qc::primitives::register(&mut vm);
    open_fast_compiler(&mut vm, load_fast)?;
    Ok(vm)
}

/// Compile one parsed program in the fast realm. Keep its AST alive across compiler calls.
pub(crate) fn compile_fast(vm: &mut Vm, ast: Value) -> Result<crate::proto::Proto, String> {
    let handle = vm.with_roots(&[ast], |vm| crate::qc::mix::call(vm, "js-compile", &[ast]))?;
    crate::qc::primitives::take_proto(vm, handle).ok_or_else(|| "js-compile: no prototype".into())
}

/// Compile a raw AST Value in the fast realm.
///
/// # Safety
/// `ast` must be a live Value owned by `vm`. If it is a Block, it must refer to a valid AST node
/// in `vm`'s Block store.
///
/// ```compile_fail
/// use ql::{Vm, js};
/// let mut vm = Vm::new();
/// let ast = js::source(&mut vm, "", "test.js").unwrap();
/// let _ = js::compile_fast(&mut vm, ast);
/// ```
pub unsafe fn compile_fast_unchecked(vm: &mut Vm, ast: Value) -> Result<crate::proto::Proto, String> {
    compile_fast(vm, ast)
}

/// Compile and execute one AST in the direct compiler's realm.
///
/// # Safety
/// `ast` must be a live Value owned by `vm`. If it is a Block, it must refer to a valid AST node
/// in `vm`'s Block store.
pub unsafe fn run_fast_ast(vm: &mut Vm, ast: Value) -> Result<(), String> {
    // SAFETY: the caller guarantees that `ast` is a live value from this VM.
    let proto = unsafe { compile_fast_unchecked(vm, ast)? };
    let f = vm.load(Box::new(proto));
    let global = vm.globals();
    vm.call(f, &[global]).map(drop).map_err(|e| crate::qc::mix::shown(vm, e))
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

/// Parses and lowers `src`. The parser's checks and the lowering recurse once per nested
/// expression, so a long chain (a minified bundle's `a + b + ...`) overflows the 8 MB main stack:
/// the work runs on a `BIG_STACK` thread.
pub fn parse_with_mode(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
    std::thread::scope(|s| {
        crate::big_stack()
            .spawn_scoped(s, || parse_on_big_stack(b, src, filename, is_module))
            .expect("spawn parse thread")
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

fn parse_on_big_stack(b: &mut Blocks, src: &str, filename: &str, is_module: bool) -> Result<Ref, String> {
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

