//! JavaScript front end: parses and checks early errors using `oxc_parser` + `oxc_semantic`, then
//! lowers the AST directly into QuenchCode `Blocks` consumed by `qc/js-interp.qc`.

use std::borrow::Cow;

use oxc_allocator::Allocator;
use oxc_ast::ast::Expression as AstExpression;
use oxc_parser::{ParseOptions, Parser};
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;

use crate::block::{Atom, Blocks, Kind, Ref};
use crate::qc::{boot, mix::{self, project}};
use crate::value::{TAG_FUNC, Value};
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
pub use re::re_tree;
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
    boot::emitter(&mut vm)?;
    open(&mut vm);
    load_source(&mut vm, &crate::qc::algebra::source(mix::PRELUDE)?, "mix-prelude", "js")?;
    load(&mut vm, &sources()?)?;
    let compiler = vm.rooted(|vm, r| project::load_blocks(vm, r, blocks, "jsc"))?;
    vm.root_forever(compiler);
    Ok((vm, compiler))
}

/// The error constructors whose name a thrown value's text starts with.
const ERROR_TYPES: [&str; 7] = [
    "SyntaxError", "ReferenceError", "TypeError", "RangeError", "URIError", "EvalError", "Test262Error",
];

/// A thrown JS value's name (when it has one) and its text: "Name: message" for an error object.
fn get_str_prop(vm: &mut Vm, obj: Value, key: &[u8]) -> Option<String> {
    let obj_get = vm.get_global("es-obj-get");
    let k = vm.string(key);
    vm.call(obj_get, &[obj, k])
        .ok()
        .and_then(|r| r.first().copied())
        .and_then(|v| vm.str_bytes(v).map(|b| String::from_utf8_lossy(b).into_owned()))
}

pub fn error_name_and_message(vm: &mut Vm, err: Value) -> (Option<String>, String) {
    let mut inner = err;
    let is_es_err = vm.get_global("es-err?");
    if is_es_err.is(TAG_FUNC) && matches!(vm.call(is_es_err, &[err]), Ok(r) if r.first().copied() == Some(Value::TRUE)) {
        let unwrap = vm.get_global("es-err-val");
        if let Ok(vr) = vm.call(unwrap, &[err]) && let Some(&u) = vr.first() {
            inner = u;
        }
    }
    let is_obj_fn = vm.get_global("es-obj?");
    let is_obj = is_obj_fn.is(TAG_FUNC)
        && matches!(vm.call(is_obj_fn, &[inner]), Ok(r) if r.first().copied() == Some(Value::TRUE));
    if is_obj && vm.get_global("es-obj-get").is(TAG_FUNC) {
        let obj_get = vm.get_global("es-obj-get");
        let name = get_str_prop(vm, inner, b"name")
            .filter(|n| !n.is_empty())
            .or_else(|| {
                let ck = vm.string(b"constructor");
                vm.call(obj_get, &[inner, ck])
                    .ok()
                    .and_then(|r| r.first().copied())
                    .and_then(|ctor| get_str_prop(vm, ctor, b"name"))
                    .filter(|n| !n.is_empty())
            });
        let msg = get_str_prop(vm, inner, b"message").unwrap_or_default();
        if let Some(n) = name {
            return (Some(n.clone()), format!("{n}: {msg}"));
        }
        if !msg.is_empty() {
            return (None, format!("Error: {msg}"));
        }
    }
    let s = crate::qc::mix::shown(vm, inner);
    let guessed = ERROR_TYPES.into_iter().find(|t| s.starts_with(t)).map(str::to_string);
    (guessed, s)
}

/// The text of an exception that ended a run: an error object's "Name: message".
fn thrown_text(vm: &mut Vm, err: Value) -> String {
    error_name_and_message(vm, err).1
}

/// Run a script through the pinned second projection, with the same residual
/// emitter used by the JS projection laws.
///
/// # Safety
/// The compiler must be the rooted value produced by `prepare_image` for this VM.
pub unsafe fn run_projected(vm: &mut Vm, compiler: Value, src: &str, name: &str) -> Result<(), String> {
    vm.rooted(|vm, r| {
        let tree = parse_with_mode(&mut vm.blocks, src, name, false)?;
        let fast = !legacy_observe_needed(&vm.blocks, tree);
        mark_fast_nodes(&mut vm.blocks, tree, fast);
        vm.adopt_syms();
        let ast = vm.block_value(tree);
        let ast = r.push(vm, ast);
        let program = project::generate(vm, r, compiler, ast, project::JS_INTERP.name)?;
        if std::env::var_os("QX_DUMP_RESIDUAL").is_some() {
            eprintln!("{}", crate::qc::mix::text(vm, program));
        }
        let proto = boot::residual(vm, program, name)?;
        let main = vm.load(Box::new(proto));
        set_fast_frames(vm, Some(fast));
        vm.call(main, &[]).map(drop).map_err(|e| thrown_text(vm, e))
    })?;
    drain_jobs(vm)
}

/// Finish a host script after its synchronous stack has unwound.
/// Nested calls such as direct eval share the host's checkpoint.
pub fn drain_jobs(vm: &mut Vm) -> Result<(), String> {
    let drain = vm.get_global("es-drain-jobs");
    vm.call(drain, &[]).map(drop).map_err(|e| thrown_text(vm, e))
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
    parse_with_mode_base(b, src, filename, is_module, None)
}

fn parse_with_mode_base(b: &mut Blocks, src: &str, filename: &str, is_module: bool, surrogate_base: Option<u32>) -> Result<Ref, String> {
    std::thread::scope(|s| {
        crate::big_stack()
            .spawn_scoped(s, || parse_on_big_stack_base(b, src, filename, is_module, surrogate_base))
            .expect("spawn parse thread")
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// True when an expression is a call expression, possibly wrapped in parentheses.
fn is_call_target_expr(e: &AstExpression<'_>) -> bool {
    match e {
        AstExpression::ParenthesizedExpression(p) => is_call_target_expr(&p.expression),
        AstExpression::CallExpression(_) => true,
        _ => false,
    }
}

fn snippet_is_call_expr(s: &str) -> bool {
    let allocator = Allocator::default();
    match Parser::new(&allocator, s, SourceType::script()).parse_expression() {
        Ok(e) => is_call_target_expr(&e),
        Err(_) => false,
    }
}

/// Annex B allows `let` as a label in sloppy code. OXC lexes an unescaped `let`
/// as a reserved word before checking for `:`, so spell such labels with the
/// equivalent escape; OXC then decodes the label name back to `let` and still
/// rejects it in strict code.
fn rewrite_let_labels(src: &str) -> Cow<'_, str> {
    if !src.contains("let") { return Cow::Borrowed(src); }
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0usize;
    let mut prev_word: Option<&[u8]> = None;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            let start = i;
            i += 2;
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' { i += 1; }
            out.extend_from_slice(&b[start..i]);
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') { i += 1; }
            i = (i + 2).min(b.len());
            out.extend_from_slice(&b[start..i]);
            continue;
        }
        if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            let start = i;
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' { i = (i + 2).min(b.len()); continue; }
                if b[i] == q { i += 1; break; }
                i += 1;
            }
            out.extend_from_slice(&b[start..i]);
            prev_word = None;
            continue;
        }
        let is_ident_char = |x: u8| x.is_ascii_alphanumeric() || x == b'_' || x == b'$' || x >= 0x80;
        if is_ident_char(c) {
            let start = i;
            while i < b.len() && is_ident_char(b[i]) { i += 1; }
            let word = &b[start..i];
            if word == b"let" {
                let mut j = i;
                while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { j += 1; }
                while j + 1 < b.len() && b[j] == b'/' && b[j + 1] == b'*' {
                    j += 2;
                    while j + 1 < b.len() && !(b[j] == b'*' && b[j + 1] == b'/') { j += 1; }
                    j = (j + 2).min(b.len());
                    while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') { j += 1; }
                }
                let label_here = j < b.len() && b[j] == b':';
                let after_break = matches!(prev_word, Some(w) if w == b"break" || w == b"continue");
                if label_here || after_break {
                    out.extend_from_slice(b"l\\u0065t");
                } else {
                    out.extend_from_slice(word);
                }
            } else {
                out.extend_from_slice(word);
            }
            prev_word = Some(word);
            continue;
        }
        if !matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0b' | b'\x0c') {
            prev_word = None;
        }
        out.push(c);
        i += 1;
    }
    if out == b { Cow::Borrowed(src) } else { Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| src.to_string())) }
}
fn parse_on_big_stack_base(b: &mut Blocks, src: &str, filename: &str, is_module: bool, surrogate_base: Option<u32>) -> Result<Ref, String> {
    let mut owned: Option<String> = match rewrite_let_labels(src) {
        Cow::Borrowed(_) => None,
        Cow::Owned(s) => Some(s),
    };
    let source_type = if is_module { SourceType::mjs() } else { SourceType::script() };
    let opts = ParseOptions { parse_regular_expression: true, ..ParseOptions::default() };
    let mut tries = 0usize;
    loop {
        let text: &str = owned.as_deref().unwrap_or(src);
        let allocator = Allocator::default();
        let ret = Parser::new(&allocator, text, source_type).with_options(opts).parse();
        let bad = ret.diagnostics.iter().find_map(|d| {
            if !d.message.contains("Cannot assign to this expression") { return None; }
            let label = d.labels.first()?;
            let span = label.span();
            let (s, e) = (span.start as usize, span.end as usize);
            if s >= e || e > text.len() || !text.is_char_boundary(s) || !text.is_char_boundary(e) { return None; }
            if snippet_is_call_expr(&text[s..e]) { Some((s, e)) } else { None }
        });
        if let Some((s, e)) = bad && tries < 256 {
            let call = text[s..e].to_string();
            let mut next = String::with_capacity(text.len() + call.len() + 24);
            next.push_str(&text[..s]);
            next.push_str("__qc_webcompat_lhs__[");
            next.push_str(&call);
            next.push(']');
            next.push_str(&text[e..]);
            drop(ret);
            owned = Some(next);
            tries += 1;
            continue;
        }
        if !ret.diagnostics.is_empty() {
            return Err(fmt_diags(filename, &ret.diagnostics));
        }
        let sem = SemanticBuilder::new().with_check_syntax_error(true).build(&ret.program);
        if !sem.diagnostics.is_empty() {
            return Err(fmt_diags(filename, &sem.diagnostics));
        }
        let strict = is_module || ret.program.directives.iter().any(|d| d.directive == "use strict");
        let mut lower = Lower { b, src: text, strict, surrogate_base };
        let stmts = lower.stmts_with_directives(&ret.program.directives, &ret.program.body)?;
        return Ok(lower.node("Script", &[stmts]));
    }
}

pub fn source(vm: &mut Vm, src: &str, filename: &str) -> Result<Value, String> {
    source_with_mode(vm, src, filename, false)
}

/// Whether code in this lowered tree can observe legacy function frames: the implicit `arguments`
/// binding, `Function.prototype.arguments`, `Function.prototype.caller`, `with` (its dynamic
/// property lookups), or code that can create such code at run time (`eval`, `Function`).
fn legacy_observe_needed(b: &crate::block::Blocks, root: crate::block::Ref) -> bool {
    use crate::block::Atom;
    let atom_str = |r: crate::block::Ref| match b.atom(r) {
        Atom::Sym(s) | Atom::Str(s) => Some(s),
        _ => None,
    };
    let mut stack = vec![root];
    while let Some(r) = stack.pop() {
        let Some(items) = b.list(r) else { continue };
        let Some(head) = items.first().and_then(|&h| atom_str(h)) else {
            // An untagged list (statements, arguments, parameters, ...).
            stack.extend_from_slice(items);
            continue;
        };
        if head == b"With" {
            return true;
        }
        if head == b"Ident" {
            if items.get(1).and_then(|&k| atom_str(k)).is_some_and(|s| {
                s == b"eval" || s == b"Function"
            }) {
                return true;
            }
            continue;
        }
        if head == b"Member" {
            let computed = matches!(items.get(3).map(|&k| b.atom(k)), Some(Atom::Int(1)));
            if let Some(&prop) = items.get(2) {
                let key = if computed {
                    b.list(prop)
                        .filter(|p| p.first().and_then(|&h| atom_str(h)) == Some(&b"Str"[..]))
                        .and_then(|p| p.get(1).and_then(|&k| atom_str(k)))
                } else {
                    atom_str(prop)
                };
                if key.is_some_and(|s| s == b"arguments" || s == b"caller" || s == b"eval" || s == b"Function") {
                    return true;
                }
            }
        }
        if head == b"Str" {
            continue;
        }
        for (i, &k) in items.iter().enumerate().skip(1) {
            let skip = match head {
                b"FuncDecl" => i == 7,
                b"FuncExpr" | b"Method" => i == 6,
                b"Arrow" => i == 5,
                _ => false,
            };
            if !skip {
                stack.push(k);
            }
        }
    }
    false
}

/// Appends the compile-time fast-frame choice to every function node in `r`, so the
/// projected compiler selects one frame representation instead of emitting both.
fn mark_fast_nodes(b: &mut Blocks, r: Ref, fast: bool) {
    if r.kind() != Kind::Node {
        return;
    }
    let kids: Vec<Ref> = b.items(r.payload()).to_vec();
    let head_atom = kids.first().is_some_and(|&h| matches!(b.atom(h), Atom::Str(_) | Atom::Sym(_)));
    let is_fn = kids.first().is_some_and(|&h| match b.atom(h) {
        Atom::Str(s) | Atom::Sym(s) => matches!(s, b"FuncDecl" | b"FuncExpr" | b"Arrow" | b"Method"),
        _ => false,
    });
    for &k in kids.iter().skip(usize::from(head_atom)) {
        mark_fast_nodes(b, k, fast);
    }
    if is_fn && kids.len() == 8 && r.kind() == Kind::Node {
        b.grow(r.payload(), if fast { Ref::FALSE } else { Ref::TRUE });
    }
}

/// Tells the runtime whether the running script can observe legacy function frames. `None` leaves
/// the current setting (a safe nested parse keeps the enclosing script's setting).
fn set_fast_frames(vm: &mut Vm, fast: Option<bool>) {
    let Some(fast) = fast else { return };
    let realm = vm.get_global("ES-R");
    if realm.is_nil() {
        return;
    }
    let key = vm.string(b"@fast-frames");
    let _ = vm.set(realm, key, if fast { Value::TRUE } else { Value::NIL });
}

pub fn source_with_mode(vm: &mut Vm, src: &str, filename: &str, is_module: bool) -> Result<Value, String> {
    let tree = parse_with_mode(&mut vm.blocks, src, filename, is_module)?;
    let fast = !legacy_observe_needed(&vm.blocks, tree);
    if !fast {
        set_fast_frames(vm, Some(false));
    }
    mark_fast_nodes(&mut vm.blocks, tree, fast);
    vm.adopt_syms();
    Ok(vm.block_value(tree))
}

/// Parse WTF-8 source bytes, preserving lone surrogate code units through the host parser.
pub fn source_bytes_with_mode(vm: &mut Vm, src: &[u8], filename: &str, is_module: bool) -> Result<Value, String> {
    let (text, base) = wtf8::source_text(src);
    let tree = parse_with_mode_base(&mut vm.blocks, &text, filename, is_module, base)?;
    let fast = !legacy_observe_needed(&vm.blocks, tree);
    if !fast {
        set_fast_frames(vm, Some(false));
    }
    mark_fast_nodes(&mut vm.blocks, tree, fast);
    vm.adopt_syms();
    Ok(vm.block_value(tree))
}

