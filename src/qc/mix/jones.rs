//! Jones optimality, per Futamura projection: the residual of mix on an interpreter with a static
//! program has no interpretive overhead, so it is as good as the program compiled directly. The
//! first projection is the program (qc-interp, js-interp, lua-interp run as residuals); the second
//! is a compiler whose output is the first projection's. `qx laws jones/`.

use super::*;
use super::lua_tests::{Outcome, Program, Projection, awfy_names, corpus_names, report_awfy, run_program};
use super::project::{self, QC_INTERP as QC};
use super::tests::{QC_INTERP, QC_PROGRAMS, generate, load_residual, run, specialize};
use crate::js;
use crate::laws;
use crate::qc::primitives;

laws! {

/// A residual's text as s-expressions: a list, a symbol or literal (strings keep their quote).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sx {
    Atom(String),
    List(Vec<Sx>),
}

/// Parses QuenchCode text into its top-level forms: `(`, `)`, `"strings"` with escapes, `;`
/// comments, quote marks (dropped) and atoms.
pub(crate) fn sexps(text: &str) -> Vec<Sx> {
    fn parse(cs: &[char], i: &mut usize, out: &mut Vec<Sx>, depth: usize) {
        while *i < cs.len() {
            match cs[*i] {
                c if c.is_whitespace() || c == '\'' => *i += 1,
                ';' => {
                    while *i < cs.len() && cs[*i] != '\n' {
                        *i += 1;
                    }
                }
                ')' => {
                    *i += 1;
                    if depth > 0 {
                        return;
                    }
                }
                '(' => {
                    *i += 1;
                    let mut kids = Vec::new();
                    parse(cs, i, &mut kids, depth + 1);
                    out.push(Sx::List(kids));
                }
                '"' => {
                    let mut s = String::from("\"");
                    *i += 1;
                    while *i < cs.len() && cs[*i] != '"' {
                        if cs[*i] == '\\' && *i + 1 < cs.len() {
                            *i += 1;
                        }
                        s.push(cs[*i]);
                        *i += 1;
                    }
                    *i += 1;
                    out.push(Sx::Atom(s));
                }
                _ => {
                    let mut s = String::new();
                    while *i < cs.len() && !cs[*i].is_whitespace() && !matches!(cs[*i], '(' | ')' | '"' | ';') {
                        s.push(cs[*i]);
                        *i += 1;
                    }
                    out.push(Sx::Atom(s));
                }
            }
        }
    }
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    parse(&cs, &mut i, &mut out, 0);
    out
}

/// What the typed-residue count found in one residual: the residues, by the generic operation.
#[derive(Debug, Default)]
pub(crate) struct Residues {
    pub total: usize,
    pub by_op: std::collections::BTreeMap<String, usize>,
}

/// The generic operations of a residual: the universal value representation's dispatch. An
/// operation in this list is a residue when every one of its operands has a statically known type.
const GENERIC_OPS: &[&str] = &[
    "+", "-", "*", "/", "//", "%", "^", "<", ">", "<=", ">=", "=", "!=", "..", "kind", "es-add", "es-sub", "es-mul",
    "es-to-num", "es-to-str", "es-to-bool", "es-typeof", "jf-to-num", "jf-to-str", "jf-to-bool",
];

/// Operations whose result is a boolean whatever their operands: comparisons and `not`. (`kind`
/// is not one: its result is a tag, but it is itself the dispatch on a value of unknown type.)
const TYPED_RESULT_OPS: &[&str] = &["<", ">", "<=", ">=", "=", "!=", "not"];

fn is_literal(a: &str) -> bool {
    a.starts_with('"') || a == "#t" || a == "#f" || a == "nil" || a.parse::<f64>().is_ok()
}

fn is_int_literal(a: &str) -> bool {
    a.parse::<i64>().is_ok()
}

/// Whether a binding's type is statically known in the scope it is walked in: `known` names
/// are literal-typed or typed-result bindings never assigned by `set!`.
#[derive(Default)]
struct Scope {
    known: std::collections::HashSet<String>,
    assigned: std::collections::HashSet<String>,
}

impl Scope {
    /// The static type of `e`: a literal, a known binding, or a typed-result operation whose
    /// operands make the result static (`+`, `-`, `*` need every operand known).
    fn is_known(&self, e: &Sx) -> bool {
        match e {
            Sx::Atom(a) => is_literal(a) || (self.known.contains(a) && !self.assigned.contains(a)),
            Sx::List(items) => match items.first() {
                Some(Sx::Atom(h)) if h == "at" || h == "do" => items.last().is_some_and(|x| self.is_known(x)),
                Some(Sx::Atom(h)) if TYPED_RESULT_OPS.contains(&h.as_str()) => true,
                Some(Sx::Atom(h)) if matches!(h.as_str(), "+" | "-" | "*") => items.len() > 1 && items[1..].iter().all(|x| self.is_known(x)),
                _ => false,
            },
        }
    }

    /// Walks `e` (under the bindings it has), counting the residues in it.
    fn walk(&mut self, e: &Sx, out: &mut Residues) {
        let Sx::List(items) = e else { return };
        let head = match items.first() {
            Some(Sx::Atom(h)) => h.as_str(),
            _ => "",
        };
        match head {
            "quote" => {}
            "let" => {
                let bindings = match items.get(1) {
                    Some(Sx::List(b)) => b.as_slice(),
                    _ => &[],
                };
                let mut bound = Vec::new();
                for b in bindings {
                    if let Sx::List(pair) = b
                        && let [Sx::Atom(name), init] = pair.as_slice()
                    {
                        self.walk(init, out);
                        bound.push((name.clone(), self.is_known(init)));
                    }
                }
                let saved = self.known.clone();
                for (name, k) in bound {
                    if k {
                        self.known.insert(name.clone());
                    } else {
                        self.known.remove(&name);
                    }
                }
                items[2..].iter().for_each(|x| self.walk(x, out));
                self.known = saved;
            }
            "for" => {
                let Some(Sx::List(spec)) = items.get(1) else { return };
                spec.iter().skip(1).for_each(|p| self.walk(p, out));
                let (Some(var), Some(start)) = (spec.first().and_then(as_atom), spec.get(1).and_then(as_atom)) else { return };
                let step = spec.get(3).and_then(as_atom).unwrap_or("1");
                let saved = self.known.clone();
                if is_int_literal(start) && is_int_literal(step) {
                    self.known.insert(var.to_string());
                } else {
                    self.known.remove(var);
                }
                items[2..].iter().for_each(|x| self.walk(x, out));
                self.known = saved;
            }
            "fn" | "define" => {
                let saved = self.known.clone();
                let (params, body) = match items.get(1) {
                    Some(Sx::List(sig)) => (sig.iter().skip(if head == "define" { 1 } else { 0 }).collect::<Vec<_>>(), &items[2..]),
                    _ => (Vec::new(), items.get(2..).unwrap_or(&[])),
                };
                for p in params {
                    if let Sx::Atom(name) = p {
                        self.known.remove(name);
                    }
                }
                body.iter().for_each(|x| self.walk(x, out));
                self.known = saved;
            }
            _ => {
                if GENERIC_OPS.contains(&head) && items.len() > 1 && items[1..].iter().all(|x| self.is_known(x)) {
                    out.total += 1;
                    *out.by_op.entry(head.to_string()).or_default() += 1;
                }
                items.iter().for_each(|x| self.walk(x, out));
            }
        }
    }
}

fn as_atom(s: &Sx) -> Option<&str> {
    match s {
        Sx::Atom(a) => Some(a.as_str()),
        Sx::List(_) => None,
    }
}

/// Every symbol a `set!` in the residual assigns: such a binding's type is not static.
fn assigned_names(e: &Sx, out: &mut std::collections::HashSet<String>) {
    if let Sx::List(items) = e {
        if let [Sx::Atom(h), Sx::Atom(name), ..] = items.as_slice()
            && h == "set!"
        {
            out.insert(name.clone());
        }
        items.iter().for_each(|x| assigned_names(x, out));
    }
}

/// The typed residues of a residual: each generic operation (`GENERIC_OPS`) whose operands all
/// have a statically known type, that is, a literal, a binding of a literal or of a typed-result
/// operation (never assigned with `set!`), or a typed-result operation itself. Such an operation
/// should be the typed operation the interpreter's facts give, not the universal one.
pub(crate) fn residues(text: &str) -> Residues {
    let forms = sexps(text);
    let mut assigned = std::collections::HashSet::new();
    forms.iter().for_each(|f| assigned_names(f, &mut assigned));
    let mut scope = Scope { known: Default::default(), assigned };
    let mut out = Residues::default();
    forms.iter().for_each(|f| scope.walk(f, &mut out));
    out
}

/// The JS interpreter's first projection on one program: its value, the instruction count of the
/// residual (its chunk and nested functions) and the residual's text.
pub(crate) fn eval_p1_counted(vm: &mut Vm, src: &str) -> Result<(Value, usize, String), String> {
    use super::project::JS_INTERP;
    use crate::qc::algebra::sources;
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let interp = sources(JS_INTERP.source)?;
    let prog = data(vm, &interp)?;
    let entry = vm.string(JS_INTERP.program.as_bytes());
    let division = list(vm, &[Value::FALSE]);
    let svals = list(vm, &[ast]);
    let prefix = vm.string(b"js");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = compile_residual(vm, residual, "test.js").map_err(|e| format!("{e}\n{shown_text}"))?;
    let count = instructions(&proto);
    let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
    let install = vm.get_global("ji-install-caller");
    vm.call(install, &[]).map_err(|e| shown(vm, e))?;
    let res = vm.call(main, &[]).map_err(|e| format!("{}\n{shown_text}", shown(vm, e)))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), count, shown_text))
}

pub(crate) fn js_vm() -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    js::open(&mut vm);
    js::load(&mut vm, &js::sources().expect("read the JS sources")).expect("load the JS sources");
    vm
}

pub(crate) fn eval_direct(vm: &mut Vm, src: &str) -> Result<Value, String> {
    use super::project::JS_INTERP;
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    call(vm, JS_INTERP.entry, &[ast])
}

pub(crate) fn val_str(vm: &mut Vm, v: Value) -> String {
    let s = call(vm, "es-to-str", &[v]).expect("es-to-str");
    String::from_utf8_lossy(vm.str_bytes(s).unwrap_or(b"")).into_owned()
}

/// One QuenchCode runtime file loaded into `vm` under its chunk name, as quench-js loads it.
fn load_qc(vm: &mut Vm, file: &str, name: &str) -> Result<(), String> {
    let path = crate::root().join(file);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let proto = boot::cached(vm, &format!("js-fast-{name}"), &text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| shown(vm, e))
}

/// The JS direct compiler (qc/js-compile.qc, set up as `quench-js` sets it up): the instruction
/// count of the prototype it compiles `src` to.
fn js_compile_instructions(src: &str) -> Result<usize, String> {
    crate::qc::disk::adopt()?;
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    crate::lib::open_all(&mut vm);
    js::open(&mut vm);
    let global = vm.globals();
    vm.set_global("_G", global);
    load_qc(&mut vm, "qc/es-prim.qc", "es-prim")?;
    load_qc(&mut vm, "qc/js-fast-rt.qc", "js-fast-rt")?;
    for (g, f) in [("JS-FN-META", Vm::set_func_metatable as fn(&mut Vm, _)), ("JS-STR-META", Vm::set_string_metatable), ("JS-NUM-META", Vm::set_num_metatable)] {
        let m = vm.get_global(g);
        f(&mut vm, m);
    }
    load_qc(&mut vm, "qc/js-re.qc", "js-re")?;
    load_qc(&mut vm, "qc/es-re.qc", "es-re")?;
    let re_init = vm.get_global("jf-re-init-fast");
    vm.call(re_init, &[]).map(drop).map_err(|e| shown(&mut vm, e))?;
    load_qc(&mut vm, "qc/js-scope.qc", "js-scope")?;
    load_qc(&mut vm, "qc/js-compile.qc", "js-compile")?;
    let ast = js::source(&mut vm, src, "test.js")?;
    let compile_fn = vm.get_global("js-compile");
    let res = vm.with_roots(&[ast], |vm| vm.call(compile_fn, &[ast]).map_err(|e| shown(vm, e)))?;
    let proto = primitives::take_proto(&mut vm, res.first().copied().unwrap_or(Value::NIL)).ok_or("js-compile: no prototype")?;
    Ok(instructions(&proto))
}

/// The JS corpus: programs with their expected values. The first four are the original
/// former `futamura_p1_matches_direct` test; the rest cover functions, closures, objects, arrays, loops
/// and try/catch.
const JS_CORPUS: &[(&str, &str)] = &[
    ("1 + 2 * 3;", "7"),
    ("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10);", "55"),
    ("function make(n) { return () => { n = n + 1; return n; }; } let inc = make(5); inc(); inc();", "7"),
    ("let o = { a: 1 }; o.b = 2; let arr = [10, 20, 30]; o.a + o.b + arr[1] + arr.length;", "26"),
    ("let add = (x, y) => x + y; add(3, 4);", "7"),
    ("let s = 0; for (let i = 1; i <= 5; i++) { s += i; } s;", "15"),
    ("let c = 0; while (c < 10) { c++; if (c === 4) break; } c;", "4"),
    ("function sum(n) { let s = 0; let i = 0; while (i < n) { i = i + 1; s = s + i; } return s; } sum(100);", "5050"),
    ("let arr = [1, 2, 3, 4]; let t = 0; for (let i = 0; i < arr.length; i++) { t += arr[i]; } t;", "10"),
    ("let o = {}; for (let i = 0; i < 3; i++) { o[i] = i * i; } o[2] + o[1];", "5"),
    ("let p = { x: { y: 5 } }; p.x.y * 2;", "10"),
    ("function counter() { let n = 0; return () => { n = n + 1; return n; }; } let k = counter(); k(); k(); k();", "3"),
    ("try { throw 42; } catch (e) { e + 1; }", "43"),
    ("function f(x) { try { if (x < 0) throw 'neg'; return 'ok'; } catch (e) { return e; } } f(-1) + f(1);", "negok"),
    ("let x = 5; x > 3 ? 'big' : 'small';", "big"),
    ("class A { x = 1; } new A().x;", "1"),
    ("class A { x = 1; y = this.x + 1; } new A().y;", "2"),
    ("class A { static s = 3; } A.s;", "3"),
    ("class A { #p = 4; get p() { return this.#p; } } new A().p;", "4"),
    ("class A { ['k'] = 5 } new A().k;", "5"),
];

/// Each JS program's first projection, made once per process: its value as a string, the residual's
/// instruction count and text. The laws read the same residuals, in a VM of their own.
static JS_P1: super::lua_tests::Memo<Result<(String, usize, String), String>> = super::lua_tests::Memo::new();

fn js_p1(src: &str) -> Result<(String, usize, String), String> {
    JS_P1.get(src.to_string(), || {
        let mut vm = js_vm();
        eval_p1_counted(&mut vm, src).map(|(v, n, text)| (val_str(&mut vm, v), n, text))
    })
}

/// The first projection of js-interp against the JS direct compiler, per program: the value
/// equals direct interpretation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js_first_projection() {
    let outcomes = crate::parallel::map(JS_CORPUS, |&(src, want)| {
        let mut vm = js_vm();
        let direct = match eval_direct(&mut vm, src) {
            Ok(v) => val_str(&mut vm, v),
            Err(e) => return (None, vec![format!("direct failed on `{src}`: {e}")]),
        };
        if direct != want {
            return (None, vec![format!("direct gives {direct} on `{src}`, want {want}")]);
        }
        let p1 = match js_p1(src) {
            Ok((v, n, _)) => (v, n),
            Err(e) => return (None, vec![format!("P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        let mut bad = Vec::new();
        if p1.0 != direct {
            bad.push(format!("P1 gives {} on `{src}`, direct {direct}", p1.0));
        }
        let jc = match js_compile_instructions(src) {
            Ok(n) => n,
            Err(e) => return (None, vec![format!("js-compile failed on `{src}`: {e}")]),
        };
        if p1.1 > jc {
            bad.push(format!("P1 {} > js-compile {jc} on `{src}`", p1.1));
        }
        let row = format!("P1 {:>6}  js-compile {:>6}  ratio {:>6.2}  {src}", p1.1, jc, p1.1 as f64 / jc.max(1) as f64);
        (Some(row), bad)
    });
    let rows: Vec<String> = outcomes.iter().filter_map(|(row, _)| row.clone()).collect();
    let bad: Vec<String> = outcomes.into_iter().flat_map(|(_, bad)| bad).collect();
    eprintln!("js first projection, instructions (residual vs js-compile):\n{}", rows.join("\n"));
    assert!(bad.is_empty(), "{} JS programs not Jones-optimal:\n{}", bad.len(), bad.join("\n"));
}

/// The binding-time violations of an interpreter's declarations (its BT-SIGS, checked by mix-bta.qc
/// after the analysis, one line each): mix's analysis of `entry` with the program's first parameter
/// static, `svals` its static argument. The analysis does not depend on the static argument.
fn bt_violation_lines(vm: &mut Vm, prog: Value, entry: &str, svals: Value, prefix: &str) -> Result<Vec<String>, String> {
    let entry = vm.string(entry.as_bytes());
    let division = list(vm, &[Value::FALSE]);
    let prefix = vm.string(prefix.as_bytes());
    call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    let text = call(vm, "bt-violations-text", &[])?;
    Ok(String::from_utf8_lossy(vm.str_bytes(text).unwrap_or(b"")).lines().map(str::to_string).collect())
}

/// The cause graph of the last analysis (mix-bta.qc's BT-ROOTS, one line a violation: its root's
/// function, reason, term and class). Returns the static-path count (class "static": not rooted in
/// dynamic program text). Prints the counts, the top 15 static-path roots, and writes every root
/// (by class) to /tmp/bt-roots.txt.
fn report_bt_roots(vm: &mut Vm) -> usize {
    let g = vm.get_global("BT-ROOTS");
    let text = String::from_utf8_lossy(vm.str_bytes(g).unwrap_or(b"")).into_owned();
    // (class, function, reason, term) -> count
    let mut counts = std::collections::BTreeMap::<(String, String, String, String), usize>::new();
    let mut stat = 0usize;
    let mut text_n = 0usize;
    for line in text.lines() {
        let Some((head, class)) = line.rsplit_once('\t') else { continue };
        let mut f = head.splitn(3, '\t');
        if class == "text" { text_n += 1 } else { stat += 1 }
        let key = (
            class.to_string(),
            f.next().unwrap_or("").to_string(),
            f.next().unwrap_or("").to_string(),
            f.next().unwrap_or("").chars().take(80).collect::<String>(),
        );
        *counts.entry(key).or_insert(0) += 1;
    }
    let mut rows: Vec<((String, String, String, String), usize)> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    let line = |((c, f, k, t), n): &((String, String, String, String), usize)| format!("{n:>4}  {c}  {f}  [{k}]  {t}\n");
    let all: String = rows.iter().map(line).collect();
    if let Err(e) = std::fs::write("/tmp/bt-roots.txt", &all) {
        eprintln!("cannot write /tmp/bt-roots.txt: {e}");
    }
    let top: String = rows.iter().filter(|r| r.0 .0 == "static").take(15).map(line).collect();
    eprintln!("static-path violations: {stat}\ndynamic-text variants: {text_n} (roots in dynamic program text: es-arg, js-parse)\ntop 15 static-path roots:\n{top}");
    stat
}

/// The binding-time declarations of js-interp hold on the static paths: no parameter it declares
/// static (S in BT-SIGS) is dynamic in mix's analysis for a reason other than dynamic program text
/// (eval's argument, the parse of run-time source). Those dynamic-text violations are legitimate and
/// reported as dynamic-text variants; the static-path ones must reach 0. The violations are the worklist.
#[law]
fn js_binding_time_types() {
    use super::project::JS_INTERP;
    let mut vm = js_vm();
    let (src, _) = JS_CORPUS[0];
    let ast = js::source(&mut vm, src, "test.js").expect("parse");
    vm.root_forever(ast);
    let prog = data(&mut vm, &sources(JS_INTERP.source).expect("js-interp source")).expect("js-interp data");
    let svals = list(&mut vm, &[ast]);
    let lines = bt_violation_lines(&mut vm, prog, JS_INTERP.program, svals, "js").unwrap_or_else(|e| panic!("mix on js-interp: {}", e.lines().next().unwrap_or("")));
    eprintln!("js binding-time violations: {} (first 40 shown)\n{}", lines.len(), lines.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    let stat = report_bt_roots(&mut vm);
    assert!(stat == 0, "{stat} static-path binding-time violations in js-interp's declarations");
}

/// The binding-time declarations of lua-interp hold (its BT-SIGS, as js-interp's do): no parameter
/// it declares static is dynamic in mix's analysis.
#[law]
fn lua_binding_time_types() {
    use super::lua_cost::{LUA_INTERP, lua_vm};
    let mut vm = lua_vm(b"");
    let chunk = crate::lua::load::source(&mut vm, b"print(1 + 2)", "test.lua").expect("parse");
    vm.root_forever(chunk);
    let prog = data(&mut vm, &LUA_INTERP).expect("lua-interp data");
    let svals = list(&mut vm, &[chunk]);
    let lines = bt_violation_lines(&mut vm, prog, "li-run", svals, "lua").unwrap_or_else(|e| panic!("mix on lua-interp: {}", e.lines().next().unwrap_or("")));
    assert!(lines.is_empty(), "{} binding-time violations in lua-interp's declarations:\n{}", lines.len(), lines.join("\n"));
}

/// The second projection on js-interp, by cogen: the JS compiler generated by P3 compiles and runs
/// the core JS corpus identically to direct interpretation.
#[law]
fn js_second_projection() {
    use super::project::JS_INTERP;
    let by_cogen = project::compiler(&JS_INTERP).expect("P3: cogen(js-interp)");
    let mut vm = js_vm();
    vm.rooted(|vm, r| {
        let compile = project::load_blocks(vm, r, &by_cogen.blocks, "jsc").expect("load jsc");
        for &(src, want) in JS_CORPUS {
            let ast = js::source(vm, src, "test.js").expect("parse");
            vm.root_forever(ast);
            let d = eval_direct(vm, src).unwrap_or_else(|e| panic!("direct failed on `{src}`: {e}"));
            let direct = val_str(vm, d);
            let residual = project::generate(vm, r, compile, ast, "js").expect("jsc generate");
            let shown_text = text(vm, residual);
            let proto = compile_residual(vm, residual, "test.js").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
            let main = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{shown_text}"))[0];
            let res = vm.call(main, &[]).unwrap_or_else(|e| panic!("{}\n{shown_text}", shown(vm, e)));
            let got = val_str(vm, res.first().copied().unwrap_or(Value::NIL));
            assert_eq!(direct, want, "direct mismatch on `{src}`");
            assert_eq!(got, direct, "P2/P3 compiler mismatch on `{src}`");
        }
    });
}

/// The staged JS interpreter (stage 1, qc/js-interp2.qc) runs over the runtime, in a VM of its own:
/// the runtime and the staged interpreter's sources, its entry `jt-run` for direct evaluation.
pub(crate) fn js2_vm() -> Vm {
    use super::project::JS2_INTERP;
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    js::open(&mut vm);
    let mut srcs: Vec<(String, &str)> = js::RUNTIME
        .iter()
        .map(|&(path, name)| (crate::qc::algebra::source(path).expect("runtime source"), name))
        .collect();
    srcs.push((sources(JS2_INTERP.source).expect("js2 sources"), "js-interp2"));
    srcs.push((sources(&["qc/js2-dyn.qc"]).expect("js2 run-time sources"), "js2-dyn"));
    js::load(&mut vm, &srcs).expect("load the JS sources");
    let install = vm.get_global("jt2-install-eval");
    vm.call(install, &[]).map_err(|e| shown(&mut vm, e)).expect("install eval");
    vm
}

/// The programs the staged interpreter's laws cover: the whole corpus, its classes included.
fn js2_corpus() -> Vec<(&'static str, &'static str)> {
    JS_CORPUS.iter().copied().collect()
}

/// The staged interpreter's classes: programs whose values the old interpreter (js-interp's class
/// code) gives, each checked by the old interpreter, js2 direct evaluation, its first projection and
/// its second projection (cogen).
const JS2_CLASS: &[(&str, &str)] = &[
    ("class A { m(x) { return x * 2; } } new A().m(21);", "42"),
    ("class P { constructor(a, b) { this.a = a; this.b = b; } sum() { return this.a + this.b; } } new P(3, 4).sum();", "7"),
    ("class S { static twice(n) { return n * 2; } } S.twice(5);", "10"),
    ("class G { constructor() { this._v = 1; } get v() { return this._v * 10; } set v(x) { this._v = x; } } let g = new G(); g.v = 4; g.v;", "40"),
    ("let k = 'hi'; class C { [k + '!']() { return 'ok'; } } new C()['hi!']();", "ok"),
    ("class A { constructor(x) { this.x = x; } f() { return this.x + 1; } } class B extends A { constructor(x) { super(x * 2); } f() { return super.f() * 10; } } new B(5).f();", "110"),
    ("class A { constructor(x) { this.x = x; } } class B extends A {} new B(9).x;", "9"),
    ("class A { get q() { return 'a'; } } class B extends A { get q() { return super.q + 'b'; } } new B().q;", "ab"),
    ("class A { static n = 2; static { A.m = A.n * 5; } } A.m;", "10"),
    ("class A { #f() { return 7; } g() { return this.#f() + 1; } } new A().g();", "8"),
    ("class A { static #s = 3; static get() { return A.#s; } } A.get();", "3"),
    ("class A { #p = 1; static has(o) { return #p in o; } } A.has(new A()) + ' ' + A.has({});", "true false"),
    ("class A { #v = 1; get #g() { return this.#v + 1; } set #g(x) { this.#v = x; } run() { this.#g = 5; return this.#g; } } new A().run();", "6"),
    ("class A { constructor() { this.t = new.target === B; } } class B extends A {} new B().t;", "true"),
    ("let r = 'no'; try { D1; } catch (e) { r = 'yes'; } class D1 {} r;", "yes"),
    ("let E = class { hi() { return 'hi'; } }; new E().hi() + E.name;", "hiE"),
    ("const K = class Inner { who() { return Inner.name; } }; new K().who();", "Inner"),
    ("class A { constructor() { this.n = 3; } f() { let g = () => this.n * 2; return g(); } } new A().f();", "6"),
    ("class A {} class B extends A { constructor() { let r; try { this.q; } catch (e) { r = 'tdz'; } super(); this.r = r; } } new B().r;", "tdz"),
    ("class A { x = 5; f = () => this.x; } let a = new A(); let f = a.f; f();", "5"),
    ("class A {} let r = 'no'; try { A(); } catch (e) { r = 'err'; } r;", "err"),
    ("class A { static s() { return 'S'; } } class B extends A {} B.s();", "S"),
    ("class A {} class B extends A {} new B() instanceof A;", "true"),
    ("class A { a = 1; b = this.a + 1; constructor() { this.c = this.b + 1; } } new A().c;", "3"),
    ("class A { constructor() { this.base = 1; } } class B extends A { x = this.base + 1; } new B().x;", "2"),
    ("class A { #p = 1; static read(o) { return o.#p; } } let r = 'no'; try { A.read({}); } catch (e) { r = 'err'; } r;", "err"),
    ("class A { static { this.z = 9; } } A.z;", "9"),
    ("let out = 0; for (let i = 0; i < 3; i++) { class Q { v = i; } out += new Q().v; } out;", "3"),
    ("class A { static f(x) { return x + 1; } } class B extends A { static f(x) { return super.f(x) * 2; } } B.f(3);", "8"),
    ("class A { get p() { return 1; } } Object.getOwnPropertyDescriptor(A.prototype, 'p').get.name;", "get p"),
    ("class A { f = class {}; } new A().f.name;", "f"),
    ("class A {} class B extends A { m() { super.v = 3; return this.v; } } new B().m();", "3"),
    ("let key = 'st'; class A { static [key]() { return 'dyn'; } } A.st();", "dyn"),
];

/// Direct evaluation by the staged interpreter (its entry on the program's AST), the value as a string.
fn js2_direct(vm: &mut Vm, src: &str) -> Result<String, String> {
    use super::project::JS2_INTERP;
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let v = call(vm, JS2_INTERP.entry, &[ast])?;
    Ok(val_str(vm, v))
}

/// The first projection of the staged interpreter on one program: its value, the residual's
/// instruction count and text (as `eval_p1_counted`, for JS2's entry).
fn js2_p1_counted(vm: &mut Vm, src: &str) -> Result<(Value, usize, String), String> {
    use super::project::JS2_INTERP;
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let interp = sources(JS2_INTERP.source)?;
    let prog = data(vm, &interp)?;
    let entry = vm.string(JS2_INTERP.program.as_bytes());
    let division = list(vm, &[Value::FALSE]);
    let svals = list(vm, &[ast]);
    let prefix = vm.string(b"js2");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = compile_residual(vm, residual, "test.js").map_err(|e| format!("{e}\n{shown_text}"))?;
    let count = instructions(&proto);
    let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
    let res = vm.call(main, &[]).map_err(|e| format!("{}\n{shown_text}", shown(vm, e)))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), count, shown_text))
}

/// The staged interpreter's first projection, per program of the stage-1 corpus: its value equals
/// direct evaluation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js2_first_projection() {
    let corpus = js2_corpus();
    let outcomes = crate::parallel::map(&corpus[..], |&(src, want)| {
        let mut vm = js2_vm();
        let direct = match js2_direct(&mut vm, src) {
            Ok(v) => v,
            Err(e) => return (None, vec![format!("js2 direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        if direct != want {
            return (None, vec![format!("js2 direct gives {direct} on `{src}`, want {want}")]);
        }
        let (value, n, _) = match js2_p1_counted(&mut vm, src) {
            Ok(r) => r,
            Err(e) => return (None, vec![format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        let p1 = val_str(&mut vm, value);
        let mut bad = Vec::new();
        if p1 != direct {
            bad.push(format!("js2 P1 gives {p1} on `{src}`, direct {direct}"));
        }
        let jc = match js_compile_instructions(src) {
            Ok(n) => n,
            Err(e) => return (None, vec![format!("js-compile failed on `{src}`: {e}")]),
        };
        if n > jc {
            bad.push(format!("js2 P1 {n} > js-compile {jc} on `{src}`"));
        }
        let row = format!("P1 {:>6}  js-compile {:>6}  ratio {:>6.2}  {src}", n, jc, n as f64 / jc.max(1) as f64);
        (Some(row), bad)
    });
    let rows: Vec<String> = outcomes.iter().filter_map(|(row, _)| row.clone()).collect();
    let bad: Vec<String> = outcomes.into_iter().flat_map(|(_, bad)| bad).collect();
    eprintln!("js2 first projection, instructions (residual vs js-compile):\n{}", rows.join("\n"));
    assert!(bad.is_empty(), "{} JS2 programs not Jones-optimal:\n{}", bad.len(), bad.join("\n"));
}

/// The binding-time declarations of the staged interpreter hold on the static paths (as js_binding_time_types).
#[law]
fn js2_binding_time_types() {
    use super::project::JS2_INTERP;
    let mut vm = js2_vm();
    let (src, _) = JS_CORPUS[0];
    let ast = js::source(&mut vm, src, "test.js").expect("parse");
    vm.root_forever(ast);
    let prog = data(&mut vm, &sources(JS2_INTERP.source).expect("js2 source")).expect("js2 data");
    let svals = list(&mut vm, &[ast]);
    let lines = bt_violation_lines(&mut vm, prog, JS2_INTERP.program, svals, "js2").unwrap_or_else(|e| panic!("mix on js2: {}", e.lines().next().unwrap_or("")));
    eprintln!("js2 binding-time violations: {} (first 40 shown)\n{}", lines.len(), lines.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    let stat = report_bt_roots(&mut vm);
    assert!(stat == 0, "{stat} static-path binding-time violations in js2-interp's declarations");
}

/// The second projection on the staged interpreter, by cogen: the compiler it yields runs the
/// stage-1 corpus identically to direct evaluation.
#[law]
fn js2_second_projection() {
    use super::project::JS2_INTERP;
    let by_cogen = project::compiler(&JS2_INTERP).expect("P3: cogen(js2-interp)");
    let mut vm = js2_vm();
    vm.rooted(|vm, r| {
        let compile = project::load_blocks(vm, r, &by_cogen.blocks, "jsc2").expect("load jsc2");
        for (src, want) in js2_corpus() {
            let ast = js::source(vm, src, "test.js").expect("parse");
            vm.root_forever(ast);
            let direct = js2_direct(vm, src).unwrap_or_else(|e| panic!("js2 direct failed on `{src}`: {e}"));
            let residual = project::generate(vm, r, compile, ast, "js2").expect("jsc2 generate");
            let shown_text = text(vm, residual);
            let proto = compile_residual(vm, residual, "test.js").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
            let main = boot::run(vm, proto).unwrap_or_else(|e| panic!("{e}\n{shown_text}"))[0];
            let res = vm.call(main, &[]).unwrap_or_else(|e| panic!("{}\n{shown_text}", shown(vm, e)));
            let got = val_str(vm, res.first().copied().unwrap_or(Value::NIL));
            assert_eq!(direct, want, "js2 direct mismatch on `{src}`");
            assert_eq!(got, direct, "js2 P2/P3 compiler mismatch on `{src}`");
        }
    });
}

/// The features the staged interpreter adds to stage 1 (qc/js2-syntax.qc), each program with its
/// value, which js-interp gives too (checked by js2_features).
const JS2_FEATURES: &[(&str, &str)] = &[
    (r#"function f(x) { let r = ''; switch (x) { case 1: r += 'a'; case 2: r += 'b'; break; case 3: r += 'c'; default: r += 'd'; } return r; } f(1) + '|' + f(2) + '|' + f(3) + '|' + f(9);"#, "ab|b|cd|d"),
    (r#"function g(x) { switch (x) { case 1: return 'a'; default: return 'd'; case 2: return 'b'; } } g(2) + g(1) + g(5);"#, "bad"),
    (r#"let t = 0; switch (3) { case 1: let k = 1; break; default: t = 7; } t;"#, "7"),
    (r#"switch (2) { case 1: 'x'; break; case 2: 'y'; }"#, "y"),
    (r#"let n = 0; for (let i = 0; i < 4; i++) { switch (i) { case 1: continue; default: n += i; } } n;"#, "5"),
    (r#"let s = ''; for (let k in { a: 1, b: 2 }) s += k; s;"#, "ab"),
    (r#"let s = ''; for (var k in { a: 1, b: 2, c: 3 }) { if (k === 'b') continue; if (k === 'c') break; s += k; } s;"#, "a"),
    (r#"let s = ''; for (const i in ['x', 'y']) s += i; s;"#, "01"),
    (r#"function P() { this.x = 1; } P.prototype.y = 2; let s = ''; for (const k in new P()) s += k; s;"#, "xy"),
    (r#"let t = 0; for (const v of [1, 2, 3]) t += v; t;"#, "6"),
    (r#"let s = ''; for (const ch of 'abc') s = ch + s; s;"#, "cba"),
    (r#"let closed = 0; const it = { [Symbol.iterator]() { let i = 0; return { next() { i++; return { value: i, done: false }; }, return() { closed = 1; return {}; } }; } }; for (const v of it) { if (v === 2) break; } closed;"#, "1"),
    (r#"let s = ''; outer: for (const a of ['x', 'y']) { for (const b of ['1', '2']) { if (b === '2') continue outer; s += a + b; } } s;"#, "x1y1"),
    (r#"let s = ''; L: for (const a of ['x', 'y']) { s += a; if (a === 'x') continue L; } s;"#, "xy"),
    (r#"let s = 0; try { I: for (let i = 0; i < 3; i++) { s += i; continue I; } throw 1; } catch (e) { s += 10; } s;"#, "13"),
    (r#"let s = ''; for (const a of ['x', 'y']) { try { s += a; if (a === 'x') continue; break; } finally { s += '!'; } } s;"#, "x!y!"),
    (r#"function g() { let s = ''; for (const a of ['x', 'y']) { try { return a; } finally { s += 'f'; } } return s; } g();"#, "x"),
    (r#"const [a, , b = 5, ...r] = [1, 2, undefined, 4, 5]; const { x, y: { z }, ...rest } = { x: 1, y: { z: 2 }, w: 3 }; a + b + z + x + r.length + rest.w;"#, "14"),
    (r#"function f({ a, b = 2 }, [c, d]) { return a + b + c + d; } f({ a: 1 }, [3, 4]);"#, "10"),
    (r#"let p = 1, q = 2; [p, q] = [q, p]; ({ x: p, y: q = 9 } = { x: 5 }); p * 10 + q;"#, "59"),
    (r#"let s = 0; for (const [k, v] of [[1, 2], [3, 4]]) s += k * v; s;"#, "14"),
    (r#"let s = ''; for (let { n } of [{ n: 'p' }, { n: 'q' }]) s += n; s;"#, "pq"),
    (r#"try { throw { m: 'hi' }; } catch ({ m }) { m + '!'; }"#, "hi!"),
    (r#"const o = { _v: 1, get v() { return this._v * 10; }, set v(x) { this._v = x; } }; o.v = 4; o.v;"#, "40"),
    (r#"const a = { x: 1 }; const b = { ...a, y: 2 }; b.x + b.y;"#, "3"),
    (r#"const k = 'zz'; const o = { [k + '1']: 5, m(a) { return a + 1; } }; o.zz1 + o.m(2);"#, "8"),
    (r#"const o = { a: { b: () => 7 } }; let n = null; (o.a?.b()) + (n?.x ?? 'd') + (o.q?.r.s === undefined ? 'u' : 'v') + (o.f?.() ?? 'z');"#, "7duz"),
    (r#"let a = null; a ??= 3; let b = 0; b ||= 4; let c = 1; c &&= 9; a + b + c;"#, "16"),
    (r#"/a(b+)c/.exec('xabbc')[1];"#, "bb"),
    (r#"let x = (1, 2, 3); let e = 2; e **= 3; x + e + 2 ** 3 ** 2;"#, "523"),
    (r#"function tag(s, ...v) { return s[0] + v[0] + s[1]; } const n = 4; tag`a${n}b`;"#, "a4b"),
    (r#"function F() { this.t = new.target === F; } function G() { return new.target === undefined; } new F().t + ':' + G();"#, "true:true"),
    (r#"function sum(a, b, c) { return a + b + c; } const xs = [1, 2]; sum(...xs, 3) + Math.max(...[1, 5, 2]);"#, "11"),
    (r#"const fs = []; for (let i = 0; i < 3; i++) fs.push(() => i); fs[0]() + fs[2]();"#, "2"),
];

/// The staged interpreter's features beyond stage 1, each program's value: js-interp gives the same
/// value (checked here), and so do the staged interpreter's direct evaluation and its first
/// projection. (The second projection of the staged interpreter is not
/// yet available: see js2_second_projection.)
#[law]
fn js2_features() {
    let outcomes = crate::parallel::map(JS2_FEATURES, |&(src, want)| {
        let mut bad = Vec::new();
        let mut vm = js_vm();
        match eval_direct(&mut vm, src) {
            Ok(v) => {
                let old = val_str(&mut vm, v);
                if old != want {
                    bad.push(format!("js-interp gives {old} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("js-interp failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        let mut vm = js2_vm();
        match js2_direct(&mut vm, src) {
            Ok(v) if v == want => {}
            Ok(v) => bad.push(format!("js2 direct gives {v} on `{src}`, want {want}")),
            Err(e) => bad.push(format!("js2 direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        let mut vm = js2_vm();
        match js2_p1_counted(&mut vm, src) {
            Ok((value, _, _)) => {
                let p1 = val_str(&mut vm, value);
                if p1 != want {
                    bad.push(format!("js2 P1 gives {p1} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        bad
    });
    let bad: Vec<String> = outcomes.into_iter().flatten().collect();
    assert!(bad.is_empty(), "{} js2 feature checks failed:\n{}", bad.len(), bad.join("\n"));
}

/// The dynamic features of the staged interpreter (with, direct and indirect eval, new Function): each
/// program's value, which js-interp gives too (checked by js2_dynamic).
const JS2_DYN: &[(&str, &str)] = &[
    (r#"let o = { a: 1, b: 2 }; let r = ''; with (o) { r = a + b; } r;"#, "3"),
    (r#"var o = { x: 1 }; var x = 'outer'; with (o) { x = 5; } o.x + ':' + x;"#, "5:outer"),
    (r#"let o = { x: 1 }; with (o) { var y = x + 1; } y;"#, "2"),
    (r#"let q = 'let'; let o = { q: 'obj' }; let r; with (o) { r = q; } r;"#, "obj"),
    (r#"let o = {}; let s; with (o) { s = typeof zz + typeof o; } s;"#, "undefinedobject"),
    (r#"let o = { t: 3 }; let s = ''; with (o) { s = typeof t; } s;"#, "number"),
    (r#"let o = { f() { return this.v; }, v: 'vv' }; let r; with (o) { r = f(); } r;"#, "vv"),
    (r#"function f(a) { let o = { a: 'obj' }; with (o) { return a; } } f('param');"#, "obj"),
    (r#"let o1 = { p: 1 }; let o2 = { q: 2 }; let r; with (o1) { with (o2) { r = p + q; } } r;"#, "3"),
    (r#"let o = { z: 'obj' }; let r; with (o) { let z = 'let'; r = z; } r;"#, "let"),
    (r#"let r; with ([1]) { r = typeof values; } r;"#, "undefined"),
    (r#"let o = {}; with (o) { newv = 4; } newv;"#, "4"),
    (r#"let x = 1; eval('x + 1');"#, "2"),
    (r#"function f() { let a = 2; return eval('a * 3'); } f();"#, "6"),
    (r#"function f() { eval('var y = 4'); return y; } f(); "#, "4"),
    (r#"function f() { eval('var y = 4'); } f(); typeof y;"#, "undefined"),
    (r#"var g = 1; eval('var h = g + 1'); h;"#, "2"),
    (r#"var gv = 'G'; function f() { let gv = 'L'; return (0, eval)('gv'); } f();"#, "G"),
    (r#"function f() { 'use strict'; eval('var z = 1'); return typeof z; } f();"#, "undefined"),
    (r#"function f() { eval('"use strict"; var w = 7; w'); return typeof w; } f();"#, "undefined"),
    (r#"eval('var q = 2; q * 10');"#, "20"),
    (r#"function f() { let c = 1; eval('c = 9'); return c; } f();"#, "9"),
    (r#"new Function('a', 'b', 'return a + b')(2, 3);"#, "5"),
    (r#"Function('return 7')();"#, "7"),
    (r#"var tv = 'outer'; function f() { eval('var tv = "inner"'); return tv; } f() + tv;"#, "innerouter"),
    (r#"function f() { eval('function inner() { return 8; }'); return inner(); } f();"#, "8"),
];

/// The dynamic features give the old interpreter's values: each program of JS2_DYN is run by
/// js-interp (eval_direct), by js2's direct evaluation and by its first projection, and each gives its
/// value.
#[law]
fn js2_dynamic() {
    let outcomes = crate::parallel::map(JS2_DYN, |&(src, want)| {
        let mut bad = Vec::new();
        let mut old = js_vm();
        match eval_direct(&mut old, src) {
            Ok(v) => {
                let got = val_str(&mut old, v);
                if got != want {
                    bad.push(format!("js-interp gives {got} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("js-interp failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        let mut vm = js2_vm();
        match js2_direct(&mut vm, src) {
            Ok(got) if got == want => {}
            Ok(got) => bad.push(format!("js2 direct gives {got} on `{src}`, want {want}")),
            Err(e) => bad.push(format!("js2 direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        let mut vm = js2_vm();
        match js2_p1_counted(&mut vm, src) {
            Ok((value, _, _)) => {
                let got = val_str(&mut vm, value);
                if got != want {
                    bad.push(format!("js2 P1 gives {got} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        bad
    });
    let bad: Vec<String> = outcomes.into_iter().flatten().collect();
    assert!(bad.is_empty(), "{} dynamic checks failed:\n{}", bad.len(), bad.join("\n"));
}

/// The result of running a residual's program in `vm`, as a string.
fn js2_run_residual(vm: &mut Vm, residual: Value) -> Result<String, String> {
    let proto = compile_residual(vm, residual, "test.js").map_err(|e| e.to_string())?;
    let main = boot::run(vm, proto).map_err(|e| e.to_string())?[0];
    let res = vm.call(main, &[]).map_err(|e| shown(vm, e))?;
    Ok(val_str(vm, res.first().copied().unwrap_or(Value::NIL)))
}

/// The staged interpreter's classes: each program's value is the old interpreter's (eval_direct on
/// JS_INTERP), and js2 gives it by direct evaluation, by its first projection and by its second
/// projection (the cogen compiler, over the whole list in one VM).
#[law]
fn js2_classes() {
    use super::project::JS2_INTERP;
    let outcomes = crate::parallel::map(JS2_CLASS, |&(src, want)| {
        let mut bad = Vec::new();
        let mut old = js_vm();
        match eval_direct(&mut old, src) {
            Ok(v) => {
                let got = val_str(&mut old, v);
                if got != want {
                    bad.push(format!("old interpreter gives {got} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("old interpreter failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        let mut vm = js2_vm();
        match js2_direct(&mut vm, src) {
            Ok(got) if got == want => {}
            Ok(got) => bad.push(format!("js2 direct gives {got} on `{src}`, want {want}")),
            Err(e) => bad.push(format!("js2 direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        match js2_p1_counted(&mut vm, src) {
            Ok((value, _, _)) => {
                let got = val_str(&mut vm, value);
                if got != want {
                    bad.push(format!("js2 P1 gives {got} on `{src}`, want {want}"));
                }
            }
            Err(e) => bad.push(format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        bad
    });
    let mut bad: Vec<String> = outcomes.into_iter().flatten().collect();
    let by_cogen = project::compiler(&JS2_INTERP).expect("P3: cogen(js2-interp)");
    let mut vm = js2_vm();
    vm.rooted(|vm, r| {
        let compile = project::load_blocks(vm, r, &by_cogen.blocks, "jsc2c").expect("load jsc2c");
        for &(src, want) in JS2_CLASS {
            let ast = js::source(vm, src, "test.js").expect("parse");
            vm.root_forever(ast);
            let residual = match project::generate(vm, r, compile, ast, "js2") {
                Ok(x) => x,
                Err(e) => {
                    bad.push(format!("jsc2c generate failed on `{src}`: {e}"));
                    continue;
                }
            };
            match js2_run_residual(vm, residual) {
                Ok(got) if got == want => {}
                Ok(got) => bad.push(format!("js2 P2 gives {got} on `{src}`, want {want}")),
                Err(e) => bad.push(format!("js2 P2 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
            }
        }
    });
    assert!(bad.is_empty(), "{} class programs wrong:\n{}", bad.len(), bad.join("\n"));
}

/// The first projection of qc-interp has no interpreter left in it: no residual names an
/// interpreter function (`qi-*`), only the guest program's own operations.
#[law]
fn qc_residual_has_no_interpretive_overhead() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    for &(src, _) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let (text, _) = specialize(&mut vm, qc, &QC_INTERP, "qi-run", &[false], &[prog]);
        let calls: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == '(' || c == ')').filter(|t| t.starts_with("qi-")).collect();
        assert!(calls.is_empty(), "{src}: the residual calls interpreter functions {calls:?}\n{text}");
    }
}

/// The first projection of qc-interp is the program, instruction for instruction (Jones
/// optimality): each guest program runs alike interpreted and specialized, and its specialized
/// functions are its own.
#[law]
fn qc_first_projection() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let interpreted = call(&mut vm, "qi-run", &[prog]).unwrap();
        assert_eq!(shown(&mut vm, interpreted), want, "interpreted: {src}");
        let (text, f) = specialize(&mut vm, qc, &QC_INTERP, "qi-run", &[false], &[prog]);
        assert_eq!(run(&mut vm, f, &[]), want, "specialized: {src}\n{text}");
        let direct = crate::qc::boot::compile(&mut vm, qc, src.as_bytes(), "direct").unwrap();
        let rdata = data(&mut vm, &text).unwrap();
        let residual = compile_data(&mut vm, qc, rdata, "residual").unwrap();
        let guest = |p: &Proto| p.protos.iter().map(|c| instructions(c)).collect::<Vec<_>>();
        assert_eq!(guest(&residual.protos[0]), guest(&direct), "{src}\n{text}");
    }
}

/// The second projection: mix specialized to qc-interp is a QuenchCode compiler, and what it
/// compiles is what the first projection gives.
#[law]
fn qc_second_projection() {
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    let compiler = project::mixed_compiler(&QC).unwrap().blocks;
    let compile = pinned(&mut vm, |vm, r| project::load_blocks(vm, r, &compiler, "qcc"));
    for &(src, want) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let residual = generate(&mut vm, compile, prog, "t");
        let (p1, _) = specialize(&mut vm, qc, &QC_INTERP, "qi-run", &[false], &[prog]);
        assert_eq!(text(&mut vm, residual), p1, "{src}");
        let f = load_residual(&mut vm, qc, residual);
        assert_eq!(run(&mut vm, f, &[]), want, "{src}");
    }
}

/// The first projection of lua-interp on AWFY: the residual prints the expected output in no more
/// instructions than lua.qc's compile of the same program.
#[law]
fn lua_first_projection() {
    let names = awfy_names();
    let results = crate::parallel::map(&names, |name| report_awfy(Projection::First, name));
    let lines: Vec<String> = results.iter().map(|(line, _)| line.clone()).collect();
    eprintln!("P1 on AWFY (instructions vs lua.qc):\n{}", lines.join("\n"));
    let unlawful: Vec<&String> = results.iter().filter(|(_, ok)| !ok).map(|(line, _)| line).collect();
    assert!(unlawful.is_empty(), "P1 is not Jones-optimal on AWFY (residual instructions <= lua.qc's):\n{}", unlawful.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}

/// The second projection on lua-interp, by cogen: the Lua compiler, run on tests/lua and AWFY. The
/// AWFY programs go first (the longest), and both kinds run as one parallel batch.
#[law]
fn lua_second_projection() {
    let by = Projection::Second;
    let jobs: Vec<Program> = awfy_names().into_iter().map(Program::Awfy).chain(corpus_names().into_iter().map(Program::Corpus)).collect();
    let (mut pass, mut fail, mut lines, mut unlawful) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for o in crate::parallel::map(&jobs, |p| run_program(by, p)) {
        match o {
            Outcome::Corpus(Ok(name)) => pass.push(name),
            Outcome::Corpus(Err(why)) => fail.push(why),
            Outcome::Awfy(line, lawful) => {
                if !lawful {
                    unlawful.push(line.clone());
                }
                lines.push(line);
            }
        }
    }
    eprintln!("P2 on tests/lua: {} pass, {} fail\n{}", pass.len(), fail.len(), fail.join("\n"));
    eprintln!("P2 on AWFY:\n{}", lines.join("\n"));
    assert!(fail.is_empty(), "P2 fails on tests/lua");
    assert!(unlawful.is_empty(), "P2 is not Jones-optimal on AWFY (residual instructions <= lua.qc's):\n{}", unlawful.join("\n"));
}

/// Typed Jones: the first projection keeps every type the interpreter's facts give, so the
/// residual never falls back to the universal value representation for a statically typed value.
/// A typed residue is a generic operation (`GENERIC_OPS`: arithmetic, comparison, `kind`, a generic
/// conversion) whose operands all have a statically known type: a literal; a binding of a literal,
/// of a comparison or `not`, or of arithmetic on known operands, never assigned by `set!`; a
/// `for` control variable with integer literal start and step; or a comparison or `not` itself.
/// `kind` is counted as a residue when its argument is known, but its result is not a known type,
/// so the test on it is not counted twice. Counted over QC P1 (`QC_PROGRAMS`), JS P1 (`JS_CORPUS`),
/// and Lua P1 and P2 on AWFY, and printed per program. The law asserts 0 over all of them.
/// Not yet counted: cells that never need boxing (no capture analysis), and tag dispatch on a
/// static tag beyond these operations.
#[law]
fn typed_residues() {
    use super::lua_tests::awfy_residual_text;
    let (mut vm, qc) = vm_with_mix().unwrap();
    load_source(&mut vm, &QC_INTERP, "qc-interp").unwrap();
    let mut rows: Vec<(String, Residues)> = Vec::new();
    for &(src, _) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let (text, _) = specialize(&mut vm, qc, &QC_INTERP, "qi-run", &[false], &[prog]);
        rows.push((format!("QC P1  {src}"), residues(&text)));
    }
    let js = crate::parallel::map(JS_CORPUS, |&(src, _)| {
        let (_, _, text) = js_p1(src).unwrap_or_else(|e| panic!("JS P1 on `{src}`: {}", e.lines().next().unwrap_or("")));
        (format!("JS P1  {src}"), residues(&text))
    });
    rows.extend(js);
    for (by, label) in [(Projection::First, "Lua P1"), (Projection::Second, "Lua P2")] {
        let texts = crate::parallel::map(&awfy_names(), |name| (name.clone(), awfy_residual_text(by, name)));
        for (name, text) in texts {
            match text {
                Ok(t) => rows.push((format!("{label}  {name}"), residues(&t))),
                Err(e) => panic!("{label} on {name}: {}", e.lines().next().unwrap_or("")),
            }
        }
    }
    let lines: Vec<String> = rows.iter().map(|(label, r)| format!("{label}: {} typed residues {:?}", r.total, r.by_op)).collect();
    eprintln!("typed residues per program (generic operations on statically typed operands):\n{}", lines.join("\n"));
    let total: usize = rows.iter().map(|(_, r)| r.total).sum();
    assert_eq!(total, 0, "the residuals keep {total} typed residues (generic operations on statically typed operands)");
}

}

#[cfg(test)]
mod typed_residue_tests {
    use super::residues;

    #[test]
    fn counts_generic_operations_on_statically_typed_operands() {
        assert_eq!(residues("(+ 1 2)").total, 1);
        assert_eq!(residues("(let ((x 1)) (+ x 2))").total, 1);
        assert_eq!(residues("(let ((x 1)) (set! x 2) (+ x 2))").total, 0);
        assert_eq!(residues("(define (f n) (+ n 1))").total, 0);
        assert_eq!(residues("(kind 3)").total, 1);
        assert_eq!(residues("(= (kind \"s\") \"string\")").total, 1);
        assert_eq!(residues("(for (i 1 n) (+ i 1))").total, 1);
        assert_eq!(residues("(for (i 1 n) (+ i n))").total, 0);
    }
}
