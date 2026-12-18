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
    let native_names = defnatives(&forms);
    let forms = crate::expand::expand_all(&forms)?;
    let facts = analyze(&forms);
    let (ops, ops_track) = crate::defop::load()?;
    let mut e = Emit::new(&facts, &ops, prims.into_iter().collect::<HashMap<_, _>>());
    e.native_names = native_names;
    e.single = crate::single::single_valued(&forms, &e.prims);
    let body = e.body(&forms, false)?;
    Ok(ops_track.add(assemble(&mut e, body, &fulls)).into())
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
    // The paths the ops' Blocks name (as `src/vm/ops.rs` resolves them for the handlers).
    let block_paths = [&["crate", "vm", "prim"][..], &["crate", "vm", "Order"], &["crate", "vm", "raw_eq"], &["crate", "heap", "table", "Grow"]];
    let uses = block_paths.iter().fold(uses, |acc, p| acc.p("#").bracket(t().id("allow").paren(t().id("unused_imports"))).id("use").path(p).p(";"));
    // The sources are inputs of the expansion: rebuild when one changes.
    let track = paths.iter().fold(t(), |acc, path| acc.id("const").id("_").p(":").p("&").bracket(t().id("u8")).p("=").id("include_bytes").p("!").paren(t().lit(Literal::string(path))).p(";"));
    let lambdas = e.functions();
    let multi = e.facts.multi;
    let mut out = uses.add(track).add(konst_struct(e.strings.len(), e.data.len())).add(program_cell());
    out = out.add(init(init_body)).add(dispatch(lambdas)).add(call_native(multi)).add(natives(&e.natives, &e.single, multi)).add(install(e));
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
/// A `#[thread_local]` static: one load, no lazy initialization (each thread's VM installs its own).
fn program_cell() -> T {
    let ty = t().path(&["std", "cell", "Cell"]).p("<").p("*").id("const").id("K").p(">");
    let init = call(&["std", "cell", "Cell", "new"], [call(&["std", "ptr", "null"], [])]);
    t().p("#").bracket(t().id("thread_local")).id("static").id("PROGRAM").p(":").add(ty).p("=").add(init).p(";").add(program_word())
}

/// `program_word` and `set_program_word`: the cell as one word, which an image saves beside its VM.
fn program_word() -> T {
    let get = t().id("PROGRAM").p(".").id("get").paren(t()).id("as").id("u64");
    let set = t().id("PROGRAM").p(".").id("set").paren(t().id("w").id("as").p("*").id("const").id("K")).p(";");
    let getter = t().id("pub").id("fn").id("program_word").paren(t()).p("->").id("u64").brace(get);
    getter.id("pub").id("fn").id("set_program_word").paren(t().id("w").p(":").id("u64")).brace(set)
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
    let p = crate::tokens::let_("p", t().id("PROGRAM").p(".").id("get").paren(t()));
    let installed = t().id("if").id("p").p(".").id("is_null").paren(t()).brace(t().id("return").id("Err").paren(t().path(&["Value", "NIL"])).p(";"));
    // SAFETY: an installed program's constants are leaked, so live for the process.
    let k = crate::tokens::let_("k", t().id("unsafe").brace(t().p("&").p("*").id("p")));
    p.add(installed).add(k)
}

/// A native's results: all of them when the program has multiple values.
fn native_ret(multi: bool) -> T {
    let ret = match multi {
        true => rt("ret", [ident("a"), crate::ops::res(), ident("r")]),
        false => t().id("vm").p(".").id("ret").paren(t().commas([ident("a"), t().p("&").bracket(ident("r"))])),
    };
    call(&["Ok"], [ret])
}

/// A native over the arguments in place on the VM stack (`av`): `body` computes `r`.
fn native(name: &str, public: bool, body: T, multi: bool) -> T {
    let params = vm_param().p(",").id("a").p(":").id("Args");
    let result = t().id("Result").p("<").id("usize").p(",").id("Value").p(">");
    let av = crate::tokens::let_("av", call(&["rt", "stack_args"], [ident("vm"), ident("a")]));
    let vis = if public { t().id("pub") } else { t() };
    allow().add(vis).id("fn").id(name).paren(params).p("->").add(result).brace(program_k().add(av).add(body).add(native_ret(multi)))
}

/// The `__call` metamethod of the program's closures: `f(args...)` from bytecode or Lua, the
/// arguments read in place after the closure itself.
fn call_native(multi: bool) -> T {
    let f = crate::tokens::let_("f", ident("av").bracket(t().usize(0)));
    let id = crate::tokens::let_("id", rt("closure_id", [t().id("k").p(".").id("meta"), ident("f")]).p(".").id("unwrap_or").paren(t().path(&["usize", "MAX"])));
    let rest = t().p("&").id("av").bracket(t().usize(1).p(".."));
    let r = crate::tokens::let_("r", tried(call(&["dispatch"], [ident("vm"), ident("k"), ident("id"), ident("f"), rest])));
    native("call_native", false, f.add(id).add(r), multi)
}

/// Each `defnative`'s VM native, `NAME_native`, which calls its function's entry directly, and
/// `NATIVES`, the program's natives by QuenchCode name.
fn natives(list: &[crate::emit::Native], single: &std::collections::HashSet<String>, multi: bool) -> T {
    let mut out = t();
    let mut rows = Vec::new();
    for n in list {
        let rust = native_name(&n.name);
        let fixed = (0..n.params).map(|i| call(&["rt", "arg"], [ident("av"), t().usize(i)]));
        let va = n.vararg.then(|| call(&["rt", "varargs"], [ident("av"), t().usize(n.params)]));
        let args = [ident("vm"), ident("k"), t().path(&["Value", "NIL"])].into_iter().chain(fixed).chain(va);
        let r = crate::tokens::let_("r", tried(call(&[&crate::emit::fn_name(n.lambda)], args)));
        out = out.add(native(&rust, true, r, multi && !single.contains(&n.name)));
        rows.push(t().paren(t().commas([t().lit(Literal::string(&n.name)), ident(&rust)])));
    }
    let ty = t().p("&").bracket(t().paren(t().commas([t().p("&").id("str"), t().path(&["crate", "vm", "NativeFn"])])));
    out.id("pub").id("const").id("NATIVES").p(":").add(ty).p("=").p("&").bracket(t().commas(rows)).p(";")
}

/// `NAME_native`: the QuenchCode name with every character Rust identifiers lack as `_`.
fn native_name(name: &str) -> String {
    let id: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("{id}_native")
}

/// The top-level `defnative` names of `forms`.
fn defnatives(forms: &[Tree]) -> Vec<String> {
    let name = |f: &Tree| match f {
        Tree::List(items) => match items.as_slice() {
            [Tree::Sym(d), Tree::List(sig), ..] if d == "defnative" => match sig.first() {
                Some(Tree::Sym(n)) => Some(n.clone()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    forms.iter().filter_map(name).collect()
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
        .add(t().id("PROGRAM").p(".").id("set").paren(ident("k")).p(";"))
        .add(call(&["init"], [ident("vm"), ident("k")]));
    t().id("pub").id("fn").id("install").paren(vm_param()).p("->").add(result()).brace(body)
}
