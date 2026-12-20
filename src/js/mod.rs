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

/// The generated JS compiler: cogen(js-interp), the second projection, as the Lua one is (`qc/gen/lua-compiler.qc`).
pub const GEN_PATH: &str = "qc/gen/js-compiler.qc";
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
    mix::mix_paths().chain([mix::BLOCK, GEN_PATH]).chain(RUNTIME.iter().map(|&(p, _)| p)).chain(project::JS_INTERP.source.iter().copied())
}

/// The startup heap's compiler text is read before QX switches to the image allocator; the
/// compiler and the target runtime are then the startup heap.
pub fn prepare_image() -> Result<impl FnOnce() -> Result<(Vm, Value), String>, String> {
    let text = crate::qc::algebra::source(GEN_PATH)?;
    Ok(move || startup(&text))
}

/// A VM with the runtime loaded and the generated compiler (`GEN_PATH`) rooted, with the compiler.
fn compiled_vm() -> Result<(Vm, Value), String> {
    startup(&crate::qc::algebra::source(GEN_PATH)?)
}

/// A VM with the libraries, the runtime and the compiler loaded from `blocks` (the generated
/// compiler's text), and the compiler's value rooted.
pub(crate) fn startup(blocks: &str) -> Result<(Vm, Value), String> {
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

/// Runs a script as the Lua CLI runs one: its residual program from the generated compiler, the
/// second projection of js-interp, runs in a fresh realm of the runtime.
pub fn run_script(path: &str, src: &str) -> Result<(), String> {
    let (mut vm, compiler) = compiled_vm()?;
    // SAFETY: `compiled_vm` roots `compiler` in `vm`.
    let result = unsafe { run_projected(&mut vm, compiler, src, path) };
    vm.flush();
    result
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

