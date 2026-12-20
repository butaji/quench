//! A whole program's expansion: its constants, its top-level forms as `init`, its functions, the
//! closure dispatch and `install`.

use std::collections::HashMap;

use proc_macro2::{Literal, TokenStream};

use ql::block::Blocks;
use crate::dev::codegen::emit::{Emit, R, allow, entry_name};
use ql::qc::reader::read_all;
use crate::dev::codegen::tokens::{T, call, ident, rt, t, tried};

/// The Rust of one program: its files (`paths`, relative to the crate root) in order, and its
/// primitives (name, Rust function). Its pieces, in file order: whole items, each formatted alone.
pub fn expand(paths: &[&str], prims: Vec<(String, String)>) -> R<Vec<TokenStream>> {
    let (mut b, mut forms) = (Blocks::default(), Vec::new());
    for path in paths {
        let src = crate::dev::tree::text(path)?;
        let file = read_all(&mut b, src.as_bytes())?;
        forms.extend_from_slice(b.items(file.payload()));
    }
    let (declared, forms) = defprims(&b, forms)?;
    let op_rows: Vec<(&str, &str)> = declared.iter().filter_map(|p| p.op.as_deref().map(|op| (p.name.as_str(), op))).collect();
    let forms = ql::qc::expand::expand_all(&mut b, &forms, &op_rows);
    let rows = declared.iter().map(|p| (p.name.clone(), p.function.clone()));
    let prims: HashMap<String, String> = prims.into_iter().chain(rows).collect();
    let names: Vec<&str> = prims.keys().map(String::as_str).collect();
    let facts = ql::qc::rust_ops::analyze(&b, &forms, &names, &crate::dev::tree::read)?;
    let ops = crate::dev::codegen::defop::load()?;
    let mut e = Emit::new(&facts, &b, &ops, prims);
    e.multi_prims = declared.iter().filter(|p| p.all).map(|p| p.name.clone()).collect();
    e.native_names = defnatives(&b, &forms);
    let body = e.body(&forms, false)?;
    let mut pieces = assemble(&mut e, body);
    pieces.push(prim_natives(&declared).add(prim_ops(&op_rows)));
    Ok(pieces.into_iter().map(Into::into).collect())
}

/// A `(defprim NAME KIND (PARAM...) RUST-FUNCTION COST)` row (`qc/lib/prims.qc`).
struct Defprim {
    name: String,
    function: String,
    /// KIND `try-all`: the function returns all its values.
    all: bool,
    /// A KIND that names an operation (not `try` or `try-all`): the op its calls compile to.
    op: Option<String>,
}

/// The program's `defprim` rows, and its other forms.
fn defprims(b: &Blocks, forms: Vec<ql::block::Ref>) -> R<(Vec<Defprim>, Vec<ql::block::Ref>)> {
    let (mut rows, mut rest) = (Vec::new(), Vec::new());
    for f in forms {
        match b.form(f) {
            Some(("defprim", &[name, kind, _, function, _])) => {
                let sym = |r| b.sym(r).map(str::to_string).ok_or_else(|| "qx gen: (defprim NAME KIND (PARAM...) RUST-FUNCTION COST)".to_string());
                let kind = sym(kind)?;
                let op = (kind != RETURN_KIND && kind != ALL_KIND).then(|| kind.clone());
                rows.push(Defprim { name: sym(name)?, function: sym(function)?, all: kind == ALL_KIND, op });
            }
            _ => rest.push(f),
        }
    }
    Ok((rows, rest))
}

/// The KIND of a primitive that returns all its values.
const ALL_KIND: &str = "try-all";
/// The KIND of a primitive that returns one value (or raises).
const RETURN_KIND: &str = "try";

/// `PRIM_OPS`: each operation primitive's name and op, so `expand_all` lowers its calls.
fn prim_ops(ops: &[(&str, &str)]) -> T {
    let rows = ops.iter().map(|(name, op)| t().paren(t().commas([t().lit(Literal::string(name)), t().lit(Literal::string(op))])));
    t().id("pub").id("const").id("PRIM_OPS").p(":").p("&").bracket(t().paren(t().commas([t().p("&").id("str"), t().p("&").id("str")])))
        .p("=").p("&").bracket(t().commas(rows)).p(";")
}

/// `PRIMS`: each declared primitive's VM native by QuenchCode name, which bytecode calls
/// (`primitives::prim_natives!`).
fn prim_natives(declared: &[Defprim]) -> T {
    let rows = declared.iter().fold(t().id("PRIMS").p(";"), |acc, p| {
        let path = crate::dev::codegen::ops::prim_path(&p.function);
        acc.id(if p.all { "all" } else { "one" }).lit(Literal::string(&p.name)).path(&path).p(",")
    });
    t().path(&["crate", "qc", "primitives", "prim_natives"]).p("!").brace(rows)
}

/// The program's items, in pieces: the head (its uses, constants, `init`, dispatch, natives and
/// `install`), then each of its function groups (`groups`).
fn assemble(e: &mut Emit, init_body: T) -> Vec<T> {
    let uses = t()
        .id("use")
        .path(&["crate", "value", "Value"])
        .p(";")
        .id("use")
        .path(&["crate", "vm"])
        .p("::")
        .brace(t().commas([ident("Args"), ident("Arith"), ident("Vm")]))
        .p(";")
        .id("use")
        .path(&["crate", "qc", "rt"])
        .p(";");
    // The paths the ops' Blocks name (as `src/vm/ops.rs` resolves them for the handlers).
    let block_paths = [&["crate", "vm", "prim"][..], &["crate", "vm", "Order"], &["crate", "heap", "table", "Grow"]];
    let uses = block_paths.iter().fold(uses, |acc, p| acc.p("#").bracket(t().id("allow").paren(t().id("unused_imports"))).id("use").path(p).p(";"));
    let lambdas = e.functions();
    let multi = e.facts.multi;
    let mut out = uses.add(konst_struct(e.strings.len(), e.data.len(), e.sites));
    out = out.add(init(init_body)).add(dispatch(lambdas)).add(call_native(multi)).add(natives(e, multi)).add(install(e));
    std::iter::once(out).chain(groups(&e.items)).collect()
}

/// The token trees of about one group's functions: each group is a module of its own, which rustc
/// gives codegen units of its own, so LLVM optimizes the groups in parallel, and an edit re-optimizes
/// only the groups whose inlined callees changed.
const GROUP_TOKENS: usize = 20000;

/// The program's functions in order, in modules `g0`, `g1`, ... of about `GROUP_TOKENS` each. Each
/// module sees the program's top level (`use super::*`), and the top level re-exports the functions.
fn groups(items: &[T]) -> Vec<T> {
    let mut out = Vec::new();
    let (mut group, mut size, mut index) = (t(), 0, 0);
    for item in items {
        group = group.add(item.clone());
        size += item.size();
        if size >= GROUP_TOKENS {
            out.push(group_module(index, std::mem::take(&mut group)));
            (size, index) = (0, index + 1);
        }
    }
    if size > 0 {
        out.push(group_module(index, group));
    }
    out
}

/// Module `g{index}` holding `functions`, and the top level's `use` of its functions.
fn group_module(index: usize, functions: T) -> T {
    let name = format!("g{index}");
    let body = t().id("use").id("super").p("::").p("*").p(";").add(functions);
    t().id("mod").id(&name).brace(body).id("use").id("self").p("::").id(&name).p("::").p("*").p(";")
}

/// Each `defnative`'s VM native, `NAME_native`, which calls its function's entry directly, and
/// `NATIVES`, the program's natives by QuenchCode name.
fn natives(e: &Emit, multi: bool) -> T {
    let mut out = t();
    let mut rows = Vec::new();
    for n in &e.natives {
        let rust = native_name(&n.name);
        let fixed = (0..n.params).map(|i| call(&["rt", "arg"], [ident("av"), t().usize(i)]));
        let va = n.vararg.then(|| call(&["rt", "varargs"], [ident("av"), t().usize(n.params)]));
        let args = [ident("vm"), ident("k"), t().path(&["Value", "NIL"])].into_iter().chain(fixed).chain(va);
        let r = crate::dev::codegen::tokens::let_("r", tried(call(&[&crate::dev::codegen::emit::fn_name(n.lambda)], args)));
        out = out.add(native(&rust, r, multi && !e.facts.single.contains(&n.name)));
        rows.push(t().paren(t().commas([t().lit(Literal::string(&n.name)), ident(&rust)])));
    }
    let ty = t().p("&").bracket(t().paren(t().commas([t().p("&").id("str"), t().path(&["crate", "vm", "NativeFn"])])));
    out.id("pub").id("const").id("NATIVES").p(":").add(ty).p("=").p("&").bracket(t().commas(rows)).p(";")
}

/// `NAME_native`: the QuenchCode name with every character Rust identifiers lack as `_`.
pub(crate) fn native_name(name: &str) -> String {
    let id: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("{id}_native")
}

/// The top-level `defnative` names of `forms`.
fn defnatives(b: &Blocks, forms: &[ql::block::Ref]) -> Vec<String> {
    let name = |&f: &ql::block::Ref| match b.form(f)? {
        ("defnative", &[sig, ..]) => b.sym(*b.list(sig)?.first()?).map(str::to_string),
        _ => None,
    };
    forms.iter().filter_map(name).collect()
}

fn result() -> T {
    t().id("Result").p("<").id("Value").p(",").id("Value").p(">")
}

fn vm_param() -> T {
    t().id("vm").p(":").p("&").id("mut").id("Vm")
}

/// The program's constants struct, its copy (`duplicate`: the same constants renamed by a VM copy,
/// fresh caches and results) and its release of the caches (`Drop`, which a leaked original never runs).
fn konst_struct(strings: usize, data: usize, sites: usize) -> T {
    let array = |n: usize| t().bracket(t().id("Value").p(";").usize(n));
    let fields = t().id("s").p(":").add(array(strings)).p(",").id("d").p(":").add(array(data)).p(",").id("meta").p(":").id("Value").p(",").id("g").p(":").id("usize").p(",").id("sites").p(":").p("*").id("mut").path(&["crate", "vm", "site", "Site"]).p(",").id("res").p(":").path(&["rt", "Results"]);
    let fresh = t().id("K").brace(t().commas([
        t().id("s").p(":").id("self").p(".").id("s").p(".").id("map").paren(ident("rename")),
        t().id("d").p(":").id("self").p(".").id("d").p(".").id("map").paren(ident("rename")),
        t().id("meta").p(":").id("rename").paren(t().id("self").p(".").id("meta")),
        t().id("g").p(":").id("self").p(".").id("g"),
        t().id("sites").p(":").add(call(&["rt", "sites"], [t().usize(sites)])),
        t().id("res").p(":").add(call(&["rt", "Results", "new"], [])),
    ]));
    let params = t().p("&").id("self").p(",").id("rename").p(":").p("&").id("dyn").id("Fn").paren(t().id("Value")).p("->").id("Value");
    let duplicate = t().id("pub").id("fn").id("duplicate").paren(params).p("->").id("K").brace(fresh);
    let release = t().id("unsafe").brace(call(&["drop"], [call(&["Box", "from_raw"], [call(&["std", "ptr", "slice_from_raw_parts_mut"], [t().id("self").p(".").id("sites"), t().usize(sites)])])]));
    let drop_impl = t().id("impl").id("Drop").id("for").id("K").brace(t().id("fn").id("drop").paren(t().p("&").id("mut").id("self")).brace(release));
    t().p("#").bracket(t().id("allow").paren(t().id("dead_code"))).id("pub").id("struct").id("K").brace(fields)
        .add(t().id("impl").id("K").brace(duplicate))
        .add(drop_impl)
}

fn init(body: T) -> T {
    let params = vm_param().p(",").id("k").p(":").p("&").id("K");
    allow().id("fn").id("init").paren(params).p("->").add(result()).brace(call(&["Ok"], [body]))
}

fn dispatch(lambdas: usize) -> T {
    let args = |n: &str| ident(n);
    let mut arms = t();
    for l in 0..lambdas {
        arms = arms.usize(l).p("=>").add(call(&[&entry_name(l)], [args("vm"), args("k"), args("f"), args("a")])).p(",");
    }
    arms = arms.id("_").p("=>").id("Err").paren(t().path(&["Value", "NIL"])).p(",");
    let params = vm_param().p(",").id("k").p(":").p("&").id("K").p(",").id("id").p(":").id("usize").p(",").id("f").p(":").id("Value").p(",").id("a").p(":").p("&").bracket(t().id("Value"));
    allow().id("fn").id("dispatch").paren(params).p("->").add(result()).brace(t().id("match").id("id").brace(arms))
}

/// The installed program's constants, or nil when it is not installed.
fn program_k() -> T {
    // The invoking module's `SLOT`: the program's place in `vm.host.programs`.
    let p = crate::dev::codegen::tokens::let_("p", t().id("vm").p(".").id("host").p(".").id("programs").bracket(t().id("SLOT")).id("as").p("*").id("const").id("K"));
    let installed = t().id("if").id("p").p(".").id("is_null").paren(t()).brace(t().id("return").id("Err").paren(t().path(&["Value", "NIL"])).p(";"));
    // SAFETY: an installed program's constants are leaked, so live for the process.
    let k = crate::dev::codegen::tokens::let_("k", t().id("unsafe").brace(t().p("&").p("*").id("p")));
    p.add(installed).add(k)
}

/// A native's results: all of them when the program has multiple values.
fn native_ret(multi: bool) -> T {
    let ret = match multi {
        true => rt("ret", [ident("a"), crate::dev::codegen::ops::res(), ident("r")]),
        false => t().id("vm").p(".").id("ret").paren(t().commas([ident("a"), t().p("&").bracket(ident("r"))])),
    };
    call(&["Ok"], [ret])
}

/// A native over the arguments in place on the VM stack (`av`): `body` computes `r`. Public: the
/// import table (`image::imports`) lists it.
fn native(name: &str, body: T, multi: bool) -> T {
    let params = vm_param().p(",").id("a").p(":").id("Args");
    let result = t().id("Result").p("<").id("usize").p(",").id("Value").p(">");
    let av = crate::dev::codegen::tokens::let_("av", call(&["rt", "stack_args"], [ident("vm"), ident("a")]));
    allow().id("pub").id("fn").id(name).paren(params).p("->").add(result).brace(program_k().add(av).add(body).add(native_ret(multi)))
}

/// The `__call` metamethod of the program's closures: `f(args...)` from bytecode or Lua, the
/// arguments read in place after the closure itself.
fn call_native(multi: bool) -> T {
    let f = crate::dev::codegen::tokens::let_("f", ident("av").bracket(t().usize(0)));
    let id = crate::dev::codegen::tokens::let_("id", rt("closure_id", [t().id("k").p(".").id("meta"), ident("f")]).p(".").id("unwrap_or").paren(t().path(&["usize", "MAX"])));
    let rest = t().p("&").id("av").bracket(t().usize(1).p(".."));
    let r = crate::dev::codegen::tokens::let_("r", tried(call(&["dispatch"], [ident("vm"), ident("k"), ident("id"), ident("f"), rest])));
    native("call_native", f.add(id).add(r), multi)
}

/// Quoted datum `d` made at install: read back from its text.
fn datum(e: &Emit, d: ql::block::Ref) -> T {
    let mut text = String::new();
    e.src.write(d, 0, &mut text);
    call(&["crate", "qc", "boot", "datum"], [ident("vm"), t().lit(Literal::byte_string(text.as_bytes()))])
}

fn install(e: &Emit) -> T {
    let strings = e.strings.iter().map(|s| t().id("vm").p(".").id("string").paren(t().lit(Literal::byte_string(s))));
    let data = e.data.iter().map(|&d| datum(e, d));
    let array = |n: usize| t().bracket(t().id("Value").p(";").usize(n));
    let mut body = t()
        .id("let")
        .id("s")
        .p(":")
        .add(array(e.strings.len()))
        .p("=")
        .bracket(t().commas(strings))
        .p(";")
        .id("let")
        .id("d")
        .p(":")
        .add(array(e.data.len()))
        .p("=")
        .bracket(t().commas(data))
        .p(";");
    let leak = call(&["Box", "leak"], [call(&["Box", "new"], [t().id("K").brace(t().commas([ident("s"), ident("d"), ident("meta"), ident("g"), ident("sites"), t().id("res").p(":").add(call(&["rt", "Results", "new"], []))]))])]);
    body = body
        .add(crate::dev::codegen::tokens::let_("meta", tried(rt("closure_meta", [t().id("call_native")]))))
        .add(crate::dev::codegen::tokens::let_("sites", call(&["rt", "sites"], [t().usize(e.sites)])))
        // The program's globals: pinned slots from `g`, nil until defined.
        .add(crate::dev::codegen::tokens::let_("g", t().id("vm").p(".").id("pin").paren(t().p("&").bracket(t().path(&["Value", "NIL"]).p(";").usize(e.facts.globals.len())))))
        .add(t().id("let").id("k").p(":").p("&").label("static").id("K").p("=").add(leak).p(";"))
        .add(t().id("vm").p(".").id("pin").paren(t().p("&").id("k").p(".").id("s")).p(";"))
        .add(t().id("vm").p(".").id("pin").paren(t().p("&").id("k").p(".").id("d")).p(";"))
        .add(t().id("vm").p(".").id("host").p(".").id("programs").bracket(t().id("SLOT")).p("=").id("k").id("as").p("*").id("const").id("K").id("as").p("*").id("const").paren(t()).p(";"))
        .add(call(&["init"], [ident("vm"), ident("k")]));
    let fresh = t().id("pub").id("fn").id("install_fresh").paren(vm_param()).p("->").add(result()).brace(body);
    // `install` runs it once per VM (native::install_once): a later install returns the same entry.
    let once = call(&["crate", "qc", "native", "install_once"], [ident("vm"), ident("SLOT"), ident("install_fresh")]);
    fresh.add(t().id("pub").id("fn").id("install").paren(vm_param()).p("->").add(result()).brace(once))
}
