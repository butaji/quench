//! A whole program's expansion: its constants, its top-level forms as `init`, its functions, the
//! closure dispatch and `install`.

use std::collections::HashMap;

use proc_macro::{Literal, TokenStream};

use crate::emit::{Emit, R, allow, entry_name};
use crate::facts::analyze;
use crate::reader::read_all;
use crate::tokens::{T, call, ident, rt, t, tried};
use crate::tree::Tree;

pub fn expand(paths: &[String], prims: Vec<(String, String)>) -> R<TokenStream> {
    let root = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| "qc_program!: CARGO_MANIFEST_DIR is not set")?;
    let (mut forms, mut fulls) = (Vec::new(), Vec::new());
    for path in paths {
        let full = std::path::Path::new(&root).join(path);
        let src = std::fs::read(&full).map_err(|e| format!("qc_program!: {}: {e}", full.display()))?;
        forms.extend(read_all(&src)?);
        fulls.push(full.display().to_string());
    }
    let forms = crate::expand::expand_all(&forms)?;
    let facts = analyze(&forms);
    let mut e = Emit::new(&facts, prims.into_iter().collect::<HashMap<_, _>>());
    let body = e.body(&forms, false)?;
    Ok(assemble(&mut e, body, &fulls).into())
}

fn assemble(e: &mut Emit, init_body: T, paths: &[String]) -> T {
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
    // The sources are inputs of the expansion: rebuild when one changes.
    let track = paths.iter().fold(t(), |acc, path| acc.id("const").id("_").p(":").p("&").bracket(t().id("u8")).p("=").id("include_bytes").p("!").paren(t().lit(Literal::string(path))).p(";"));
    let lambdas = e.functions();
    let max_arity = e.max_arity;
    let (vararg, multi) = (e.has_vararg, e.facts.multi);
    let mut out = uses.add(track).add(konst_struct(e.strings.len(), e.data.len())).add(program_cell());
    out = out.add(init(init_body)).add(dispatch(lambdas)).add(call_native(max_arity, vararg, multi)).add(install(e));
    e.items.iter().fold(out, |acc, item| acc.add(item.clone()))
}

fn result() -> T {
    t().id("Result").p("<").id("Value").p(",").id("Value").p(">")
}

fn vm_param() -> T {
    t().id("vm").p(":").p("&").id("mut").id("Vm")
}

fn konst_struct(strings: usize, data: usize) -> T {
    let array = |n: usize| t().bracket(t().id("Value").p(";").usize(n));
    let fields = t().id("s").p(":").add(array(strings)).p(",").id("d").p(":").add(array(data)).p(",").id("meta").p(":").id("Value").p(",").id("g").p(":").id("usize").p(",").id("sites").p(":").p("*").id("mut").path(&["crate", "vm", "site", "Site"]).p(",").id("res").p(":").path(&["rt", "Results"]);
    t().p("#").bracket(t().id("allow").paren(t().id("dead_code"))).id("pub").id("struct").id("K").brace(fields)
}

/// The installed program's constants, for the `__call` native.
fn program_cell() -> T {
    let ty = t().path(&["std", "cell", "Cell"]).p("<").id("Option").p("<").p("&").label("static").id("K").p(">").p(">");
    let init = t().id("const").brace(call(&["std", "cell", "Cell", "new"], [ident("None")]));
    let decl = t().id("static").id("PROGRAM").p(":").add(ty).p("=").add(init).p(";");
    t().id("thread_local").p("!").brace(decl)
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

/// The `__call` metamethod of the program's closures: `f(args...)` from bytecode or Lua. The
/// arguments are copied from the VM stack into a stack array of the program's largest arity (all
/// of them when a function takes varargs); all the results go back when the program has multiple
/// values.
fn call_native(max_arity: usize, vararg: bool, multi: bool) -> T {
    let args = match vararg {
        true => t().path(&["rt", "call_args_all"]),
        false => t().path(&["rt", "call_args"]).p("::").p("<").usize(max_arity).p(">"),
    };
    let ret = match multi {
        true => rt("ret", [ident("a"), crate::ops::res(), ident("r")]),
        false => t().id("vm").p(".").id("ret").paren(t().commas([ident("a"), t().p("&").bracket(ident("r"))])),
    };
    let params = vm_param().p(",").id("a").p(":").id("Args");
    let result = t().id("Result").p("<").id("usize").p(",").id("Value").p(">");
    let body = t()
        .add(crate::tokens::let_("k", tried(program_with(t().id("p").p(".").id("get").paren(t())).p(".").id("ok_or").paren(t().path(&["Value", "NIL"])))))
        .add(crate::tokens::let_("f", t().id("vm").p(".").id("arg").paren(t().commas([ident("a"), t().usize(0)]))))
        .add(t().id("let").paren(t().commas([ident("args"), ident("n")])).p("=").add(args).paren(t().commas([ident("vm"), ident("a")])).p(";"))
        .add(crate::tokens::let_("id", rt("closure_id", [t().id("k").p(".").id("meta"), ident("f")]).p(".").id("unwrap_or").paren(t().path(&["usize", "MAX"]))))
        .add(crate::tokens::let_("r", tried(call(&["dispatch"], [ident("vm"), ident("k"), ident("id"), ident("f"), t().p("&").id("args").bracket(t().p("..").id("n"))]))))
        .add(call(&["Ok"], [ret]));
    allow().id("fn").id("call_native").paren(params).p("->").add(result).brace(body)
}

/// `PROGRAM.with(|p| body)`.
fn program_with(body: T) -> T {
    t().id("PROGRAM").p(".").id("with").paren(t().p("|").id("p").p("|").add(body))
}

/// `crate::tree::Tree` building `d` (symbols as strings: the data form).
fn tree(d: &Tree) -> T {
    let ctor = |name: &str, arg: T| call(&["crate", "tree", "Tree", name], [arg]);
    match d {
        Tree::List(items) => ctor("List", t().id("vec").p("!").bracket(t().commas(items.iter().map(tree)))),
        Tree::Str(s) => ctor("Str", t().lit(Literal::byte_string(s)).p(".").id("to_vec").paren(t())),
        Tree::Sym(s) => ctor("Str", t().lit(Literal::byte_string(s.as_bytes())).p(".").id("to_vec").paren(t())),
        Tree::Int(i) => ctor("Int", t().int(*i)),
        Tree::Float(f) => ctor("Float", call(&["f64", "from_bits"], [t().lit(Literal::u64_suffixed(f.to_bits()))])),
        Tree::Bool(b) => ctor("Bool", t().id(if *b { "true" } else { "false" })),
        Tree::Nil | Tree::Node(..) => t().path(&["crate", "tree", "Tree", "Nil"]),
    }
}

fn install(e: &Emit) -> T {
    let strings = e.strings.iter().map(|s| t().id("vm").p(".").id("string").paren(t().lit(Literal::byte_string(s))));
    let data = e.data.iter().map(|d| t().id("vm").p(".").id("from_tree").paren(t().p("&").add(tree(d))));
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
        .add(crate::tokens::let_("meta", tried(rt("closure_meta", [t().id("call_native")]))))
        .add(crate::tokens::let_("sites", call(&["rt", "sites"], [t().usize(e.sites)])))
        // The program's globals: registry slots from `g`, nil until defined.
        .add(crate::tokens::let_("g", t().id("vm").p(".").id("registry").p(".").id("len").paren(t())))
        .add(t().id("vm").p(".").id("registry").p(".").id("resize").paren(t().commas([t().id("g").p("+").usize(e.facts.globals.len()), t().path(&["Value", "NIL"])])).p(";"))
        .add(t().id("let").id("k").p(":").p("&").label("static").id("K").p("=").add(leak).p(";"))
        .add(t().id("vm").p(".").id("registry").p(".").id("extend_from_slice").paren(t().p("&").id("k").p(".").id("s")).p(";"))
        .add(t().id("vm").p(".").id("registry").p(".").id("extend_from_slice").paren(t().p("&").id("k").p(".").id("d")).p(";"))
        .add(program_with(t().id("p").p(".").id("set").paren(t().id("Some").paren(ident("k")))).p(";"))
        .add(call(&["init"], [ident("vm"), ident("k")]));
    t().id("pub").id("fn").id("install").paren(vm_param()).p("->").add(result()).brace(body)
}
