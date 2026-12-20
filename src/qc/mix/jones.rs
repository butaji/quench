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
use crate::block::{Atom, Blocks, Head, Kind, Ref};
use crate::qc::reader::read_data;

laws! {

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

fn is_literal(b: &Blocks, r: Ref) -> bool {
    matches!(b.atom(r), Atom::Str(_) | Atom::Int(_) | Atom::Float(_) | Atom::Bool(_) | Atom::Nil)
}

fn is_int_literal(b: &Blocks, r: Ref) -> bool {
    matches!(b.atom(r), Atom::Int(_))
}

/// Whether a binding's type is statically known in the scope it is walked in: `known` names
/// are literal-typed or typed-result bindings never assigned by `set!`.
#[derive(Default)]
struct Scope {
    known: std::collections::HashSet<Ref>,
    assigned: std::collections::HashSet<Ref>,
}

impl Scope {
    /// The static type of `e`: a literal, a known binding, or a typed-result operation whose
    /// operands make the result static (`+`, `-`, `*` need every operand known).
    fn is_known(&self, b: &Blocks, e: Ref) -> bool {
        if is_literal(b, e) {
            return true;
        }
        if e.kind() == Kind::Sym {
            return self.known.contains(&e) && !self.assigned.contains(&e);
        }
        let Some(items) = b.list(e) else { return false };
        match items.first().and_then(|&r| b.sym(r)) {
            Some("at" | "do") => items.last().is_some_and(|&x| self.is_known(b, x)),
            Some(h) if TYPED_RESULT_OPS.contains(&h) => true,
            Some("+" | "-" | "*") => items.len() > 1 && items[1..].iter().all(|&x| self.is_known(b, x)),
            _ => false,
        }
    }

    /// Walks `e` (under the bindings it has), counting the residues in it.
    fn walk(&mut self, b: &Blocks, e: Ref, out: &mut Residues) {
        let Some(items) = b.list(e) else { return };
        let head = items.first().and_then(|&r| b.sym(r)).unwrap_or("");
        match head {
            "quote" => {}
            "let" => {
                let bindings = items.get(1).and_then(|&r| b.list(r)).unwrap_or(&[]);
                let mut bound = Vec::new();
                for &binding in bindings {
                    if let Some(pair) = b.list(binding)
                        && let [name, init] = pair
                    {
                        self.walk(b, *init, out);
                        bound.push((*name, self.is_known(b, *init)));
                    }
                }
                let saved = self.known.clone();
                for (name, k) in bound {
                    if k {
                        self.known.insert(name);
                    } else {
                        self.known.remove(&name);
                    }
                }
                items[2..].iter().for_each(|&x| self.walk(b, x, out));
                self.known = saved;
            }
            "for" => {
                let Some(spec) = items.get(1).and_then(|&r| b.list(r)) else { return };
                spec.iter().skip(1).for_each(|&p| self.walk(b, p, out));
                let (Some(&var), Some(&start)) = (spec.first(), spec.get(1)) else { return };
                if var.kind() != Kind::Sym {
                    return;
                }
                let step_is_int = spec.get(3).is_none_or(|&step| is_int_literal(b, step));
                let saved = self.known.clone();
                if is_int_literal(b, start) && step_is_int {
                    self.known.insert(var);
                } else {
                    self.known.remove(&var);
                }
                items[2..].iter().for_each(|&x| self.walk(b, x, out));
                self.known = saved;
            }
            "fn" | "define" => {
                let saved = self.known.clone();
                let params = items.get(1).and_then(|&sig| b.list(sig)).unwrap_or_default();
                for &p in params.iter().skip(if head == "define" { 1 } else { 0 }) {
                    if p.kind() == Kind::Sym {
                        self.known.remove(&p);
                    }
                }
                items.get(2..).unwrap_or_default().iter().for_each(|&x| self.walk(b, x, out));
                self.known = saved;
            }
            _ => {
                if GENERIC_OPS.contains(&head) && items.len() > 1 && items[1..].iter().all(|&x| self.is_known(b, x)) {
                    out.total += 1;
                    *out.by_op.entry(head.to_string()).or_default() += 1;
                }
                items.iter().for_each(|&x| self.walk(b, x, out));
            }
        }
    }
}

/// Every symbol a `set!` in the residual assigns: such a binding's type is not static.
fn assigned_names(b: &Blocks, e: Ref, out: &mut std::collections::HashSet<Ref>) {
    if let Some(items) = b.list(e) {
        if let [h, name, ..] = items
            && b.sym(*h) == Some("set!")
            && name.kind() == Kind::Sym
        {
            out.insert(*name);
        }
        if items.first().is_some_and(|&h| h == Ref::head(Head::Quote)) {
            return;
        }
        items.iter().for_each(|&x| assigned_names(b, x, out));
    }
}

/// The typed residues of a residual: each generic operation (`GENERIC_OPS`) whose operands all
/// have a statically known type, that is, a literal, a binding of a literal or of a typed-result
/// operation (never assigned with `set!`), or a typed-result operation itself. Such an operation
/// should be the typed operation the interpreter's facts give, not the universal one.
pub(crate) fn residues(text: &str) -> Residues {
    try_residues(text).unwrap_or_else(|e| panic!("typed residue parse: {e}"))
}

fn try_residues(text: &str) -> Result<Residues, String> {
    let mut blocks = Blocks::default();
    let forms = read_data(&mut blocks, text.as_bytes())?;
    let forms = blocks.list(forms).expect("reader returns a list of forms");
    let mut assigned = std::collections::HashSet::new();
    forms.iter().for_each(|&f| assigned_names(&blocks, f, &mut assigned));
    let mut scope = Scope { known: Default::default(), assigned };
    let mut out = Residues::default();
    forms.iter().for_each(|&f| scope.walk(&blocks, f, &mut out));
    Ok(out)
}

/// The JS interpreter's first projection on one program: its value, the instruction count of the
/// residual (its chunk and nested functions) and the residual's text.
pub(crate) fn eval_p1_counted(vm: &mut Vm, src: &str) -> Result<(Value, usize, String), String> {
    eval_interpreter_p1_counted(vm, src, &project::JS_INTERP, Some("ji-install-caller"))
}

fn eval_interpreter_p1_counted(
    vm: &mut Vm,
    src: &str,
    interpreter: &project::Interpreter,
    install_caller: Option<&str>,
) -> Result<(Value, usize, String), String> {
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let interp = crate::qc::algebra::sources(interpreter.source)?;
    let residual = project::specialize(vm, &interp, interpreter.program, &[false], &[ast], interpreter.name)?;
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = boot::residual(vm, residual, "test.js").map_err(|e| format!("{e}\n{shown_text}"))?;
    let count = instructions(&proto);
    if let Some(name) = install_caller {
        let install = vm.get_global(name);
        vm.call(install, &[]).map_err(|e| shown(vm, e))?;
    }
    let res = boot::run(vm, proto).map_err(|e| format!("{}\n{shown_text}", e))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), count, shown_text))
}

pub(crate) fn js_vm() -> Vm {
    interpreter_vm(&project::JS_INTERP, "js-interp", "read the JS sources")
}

fn interpreter_vm(interpreter: &project::Interpreter, chunk: &'static str, source_error: &str) -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    js::open(&mut vm);
    let srcs = js::sources_for(interpreter, chunk).expect(source_error);
    js::load(&mut vm, &srcs).expect("load the JS sources");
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

/// Instruction count for the same direct compiler used by the JS CLI.
fn js_compile_instructions(src: &str) -> Result<usize, String> {
    let mut vm = js::fast_vm()?;
    let ast = js::source(&mut vm, src, "test.js")?;
    let proto = js::compile_fast(&mut vm, ast)?;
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
    JS_P1.get(format!("js:{src}"), || {
        let mut vm = js_vm();
        eval_p1_counted(&mut vm, src).map(|(v, n, text)| (val_str(&mut vm, v), n, text))
    })
}

fn js2_p1(src: &str) -> Result<(String, usize, String), String> {
    JS_P1.get(format!("js2:{src}"), || {
        let mut vm = js2_vm();
        js2_p1_counted(&mut vm, src).map(|(v, n, text)| (val_str(&mut vm, v), n, text))
    })
}

fn js_direct_str(vm: &mut Vm, src: &str) -> Result<String, String> {
    eval_direct(vm, src).map(|v| val_str(vm, v))
}

/// The first projection of js-interp against the JS direct compiler, per program: the value
/// equals direct interpretation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js_first_projection() {
    first_projection("js", JS_CORPUS, js_vm, js_direct_str, js_p1);
}

fn first_projection(
    kind: &str,
    corpus: &[(&str, &str)],
    make_vm: fn() -> Vm,
    direct_eval: fn(&mut Vm, &str) -> Result<String, String>,
    p1_eval: fn(&str) -> Result<(String, usize, String), String>,
) {
    let outcomes = crate::parallel::map(corpus, |&(src, want)| {
        let mut vm = make_vm();
        let direct = match direct_eval(&mut vm, src) {
            Ok(v) => v,
            Err(e) => return (None, vec![format!("{kind} direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        if direct != want {
            return (None, vec![format!("{kind} direct gives {direct} on `{src}`, want {want}")]);
        }
        let p1 = match p1_eval(src) {
            Ok(p1) => p1,
            Err(e) => return (None, vec![format!("{kind} P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        let mut bad = Vec::new();
        if p1.0 != direct {
            bad.push(format!("{kind} P1 gives {} on `{src}`, direct {direct}", p1.0));
        }
        let jc = match js_compile_instructions(src) {
            Ok(n) => n,
            Err(e) => return (None, vec![format!("js-compile failed on `{src}`: {e}")]),
        };
        if p1.1 > jc {
            bad.push(format!("{kind} P1 {} > js-compile {jc} on `{src}`", p1.1));
        }
        let row = format!("P1 {:>6}  js-compile {:>6}  ratio {:>6.2}  {src}", p1.1, jc, p1.1 as f64 / jc.max(1) as f64);
        (Some(row), bad)
    });
    let rows: Vec<String> = outcomes.iter().filter_map(|(row, _)| row.clone()).collect();
    let bad: Vec<String> = outcomes.into_iter().flat_map(|(_, bad)| bad).collect();
    eprintln!("{kind} first projection, instructions (residual vs js-compile):\n{}", rows.join("\n"));
    assert!(bad.is_empty(), "{} {kind} programs not Jones-optimal:\n{}", bad.len(), bad.join("\n"));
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

/// A later dynamic declaration cannot silently erase an earlier static contract.
#[law]
fn conflicting_binding_time_declarations_are_reported() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let prog = data(&mut vm, r#"
        (define BT-SIGS '(("identity" S)))
        (define BT-SIGS '(("identity" D)))
        (define (identity x) x)
    "#).unwrap();
    let svals = list(&mut vm, &[Value::int(1)]);
    let lines = bt_violation_lines(&mut vm, prog, "identity", svals, "test").unwrap();
    assert!(lines.iter().any(|s| s.contains("conflicting declarations for identity")), "{lines:?}");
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
    let mut vm = js_vm();
    second_projection(&mut vm, &project::JS_INTERP, JS_CORPUS, "jsc", "", |vm, src| {
        eval_direct(vm, src).map(|v| val_str(vm, v))
    });
}

fn first_text_mismatch(a: &str, b: &str) -> Option<(usize, String, String)> {
    let at = a.bytes().zip(b.bytes()).position(|(a, b)| a != b).unwrap_or(a.len().min(b.len()));
    if at == a.len() && at == b.len() {
        return None;
    }
    let excerpt = |text: &str| {
        let bytes = text.as_bytes();
        let from = at.saturating_sub(32).min(bytes.len());
        let to = (at + 64).min(bytes.len());
        String::from_utf8_lossy(&bytes[from..to]).into_owned()
    };
    Some((at, excerpt(a), excerpt(b)))
}

fn second_projection(
    vm: &mut Vm,
    interpreter: &project::Interpreter,
    corpus: &[(&str, &str)],
    compiler_name: &str,
    label: &str,
    mut direct_eval: impl FnMut(&mut Vm, &str) -> Result<String, String>,
) {
    let by_cogen = project::compiler(interpreter).unwrap_or_else(|e| panic!("P3: cogen({}): {e}", interpreter.name));
    vm.rooted(|vm, r| {
        let compile = project::load_blocks(vm, r, &by_cogen.blocks, compiler_name).unwrap_or_else(|e| panic!("load {compiler_name}: {e}"));
        for &(src, want) in corpus {
            let ast = js::source(vm, src, "test.js").expect("parse");
            vm.root_forever(ast);
            let direct = direct_eval(vm, src).unwrap_or_else(|e| panic!("{label}direct failed on `{src}`: {e}"));
            let first = project::first(vm, interpreter, ast).unwrap_or_else(|e| panic!("{label}P1 failed on `{src}`: {e}"));
            let first_text = text(vm, first);
            let residual = project::generate(vm, r, compile, ast, interpreter.name).expect("compiler generate");
            let shown_text = text(vm, residual);
            let typed = residues(&shown_text);
            assert!(typed.total == 0, "{label}P2 residual has {} typed residues {:?} on `{src}`", typed.total, typed.by_op);
            if let Some((at, p1_excerpt, p2_excerpt)) = first_text_mismatch(&first_text, &shown_text) {
                panic!("{label}P2 residual differs from P1 at byte {at} on `{src}`; P1 {p1_excerpt:?}, P2 {p2_excerpt:?}");
            }
            let proto = boot::residual(vm, residual, "test.js").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
            let res = boot::run(vm, proto).unwrap_or_else(|e| panic!("{}\n{shown_text}", e));
            let got = val_str(vm, res.first().copied().unwrap_or(Value::NIL));
            assert_eq!(direct, want, "{label}direct mismatch on `{src}`");
            assert_eq!(got, direct, "{label}P2/P3 compiler mismatch on `{src}`");
        }
    });
}

/// The staged JS interpreter (stage 1, qc/js-interp2.qc) runs over the runtime, in a VM of its own:
/// the runtime and the staged interpreter's sources, its entry `jt-run` for direct evaluation.
pub(crate) fn js2_vm() -> Vm {
    let mut vm = interpreter_vm(&project::JS2_INTERP, "js-interp2", "js2 sources");
    let dyn_src = crate::qc::algebra::sources(&["qc/js2-dyn.qc"]).expect("js2 run-time sources");
    js::load(&mut vm, &[(dyn_src, "js2-dyn")]).expect("load js2-dyn");
    let install = vm.get_global("jt2-install-eval");
    vm.call(install, &[]).map_err(|e| shown(&mut vm, e)).expect("install eval");
    vm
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
    (r#"let x = 1; function mutate() { eval('x = 8'); } mutate(); x;"#, "8"),
    (r#"new Function('a', 'b', 'return a + b')(2, 3);"#, "5"),
    (r#"Function('return 7')();"#, "7"),
    (r#"var tv = 'outer'; function f() { eval('var tv = "inner"'); return tv; } f() + tv;"#, "innerouter"),
    (r#"function f() { eval('function inner() { return 8; }'); return inner(); } f();"#, "8"),
];

/// The dynamic features give the old interpreter's values, by js2 direct evaluation, P1 and P2.
#[law]
fn js2_dynamic() {
    js2_check_corpus(JS2_DYN, "dynamic");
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
    eval_interpreter_p1_counted(vm, src, &project::JS2_INTERP, None)
}

/// The staged interpreter's first projection, per program of the stage-1 corpus: its value equals
/// direct evaluation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js2_first_projection() {
    first_projection("js2", JS_CORPUS, js2_vm, js2_direct, js2_p1);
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
    let mut vm = js2_vm();
    second_projection(&mut vm, &project::JS2_INTERP, JS_CORPUS, "jsc2", "js2 ", |vm, src| js2_direct(vm, src));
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
    (r#"let x = 1; function change() { x = 9; } change(); x;"#, "9"),
    (r#"let x = 1; { let x = 2; } x;"#, "1"),
    (r#"let x = 6; function read() { return x; } read();"#, "6"),
    (r#"let result = 'miss'; function read() { return x; } try { read(); } catch (e) { result = 'tdz'; } let x = 6; result;"#, "tdz"),
    (r#"const x = 1; let result = 'miss'; try { x = 2; } catch (e) { result = 'const'; } result;"#, "const"),
];

/// Checks one staged-interpreter corpus against the old interpreter, direct staged evaluation, P1
/// and P2. `kind` keeps failures distinct for the two law names below.
fn js2_check_corpus(corpus: &[(&str, &str)], kind: &str) {
    let outcomes = crate::parallel::map(corpus, |&(src, want)| {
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
        let ast = match js::source(&mut vm, src, "test.js") {
            Ok(ast) => ast,
            Err(e) => {
                bad.push(format!("js2 P1 parse failed on `{src}`: {e}"));
                return bad;
            }
        };
        let p1 = match project::first(&mut vm, &project::JS2_INTERP, ast) {
            Ok(p1) => p1,
            Err(e) => {
                bad.push(format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or("")));
                return bad;
            }
        };
        let p1_text = text(&mut vm, p1);
        let typed = residues(&p1_text);
        if typed.total != 0 {
            bad.push(format!("js2 P1 keeps {} typed residues {:?} on `{src}`", typed.total, typed.by_op));
        }
        match js2_run_residual(&mut vm, p1) {
            Ok(got) if got == want => {}
            Ok(got) => bad.push(format!("js2 P1 gives {got} on `{src}`, want {want}")),
            Err(e) => bad.push(format!("js2 P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
        }
        bad
    });
    let mut bad: Vec<String> = outcomes.into_iter().flatten().collect();
    let by_cogen = project::compiler(&project::JS2_INTERP).expect("P3: cogen(js2-interp)");
    let mut vm = js2_vm();
    vm.rooted(|vm, r| {
        let compile = project::load_blocks(vm, r, &by_cogen.blocks, "jsc2c").expect("load jsc2c");
        for &(src, want) in corpus {
            let ast = match js::source(vm, src, "test.js") {
                Ok(ast) => ast,
                Err(e) => {
                    bad.push(format!("js2 P2 parse failed on `{src}`: {e}"));
                    continue;
                }
            };
            vm.root_forever(ast);
            let residual = match project::generate(vm, r, compile, ast, "js2") {
                Ok(x) => x,
                Err(e) => {
                    bad.push(format!("js2 P2 generate failed on `{src}`: {e}"));
                    continue;
                }
            };
            let p2_text = text(vm, residual);
            let typed = residues(&p2_text);
            if typed.total != 0 {
                bad.push(format!("js2 P2 keeps {} typed residues {:?} on `{src}`", typed.total, typed.by_op));
            }
            if let Ok(p1) = project::first(vm, &project::JS2_INTERP, ast) {
                let p1_text = text(vm, p1);
                if let Some((at, p1_excerpt, p2_excerpt)) = first_text_mismatch(&p1_text, &p2_text) {
                    bad.push(format!("js2 P2 residual differs from P1 at byte {at} on `{src}`; P1 {p1_excerpt:?}, P2 {p2_excerpt:?}"));
                }
            } else {
                bad.push(format!("js2 P1 failed while checking P2 equality on `{src}`"));
            }
            // Each program runs in a fresh realm, as the direct and P1 checks do (one VM each).
            call(vm, "es-realm-reset", &[]).expect("es-realm-reset");
            call(vm, "jt2-install-eval", &[]).expect("install eval");
            match js2_run_residual(vm, residual) {
                Ok(got) if got == want => {}
                Ok(got) => bad.push(format!("js2 P2 gives {got} on `{src}`, want {want}")),
                Err(e) => bad.push(format!("js2 P2 failed on `{src}`: {}", e.lines().next().unwrap_or(""))),
            }
        }
    });
    assert!(bad.is_empty(), "{} js2 {kind} checks failed:\n{}", bad.len(), bad.join("\n"));
}

/// Every staged feature agrees with the old interpreter, and runs through direct, P1 and P2.
#[law]
fn js2_features() {
    js2_check_corpus(JS2_FEATURES, "feature");
}

/// The result of running a residual's program in `vm`, as a string.
fn js2_run_residual(vm: &mut Vm, residual: Value) -> Result<String, String> {
    let proto = boot::residual(vm, residual, "test.js")?;
    let res = boot::run(vm, proto)?;
    Ok(val_str(vm, res.first().copied().unwrap_or(Value::NIL)))
}

/// The staged interpreter's classes agree across the old interpreter, direct evaluation, P1 and P2.
#[law]
fn js2_classes() {
    js2_check_corpus(JS2_CLASS, "class");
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

/// Inspect residual code for generic operations whose operands have statically known
/// types. This checks literals, immutable bindings, typed results and integer loop indices.
/// It does not establish absence of unnecessary boxes or all static tag dispatch.
/// Neither execution of AWFY nor instruction counting is required for this law.
#[law]
fn typed_residues() {
    use super::lua_tests::awfy_residual_text;
    let (mut vm, _) = vm_with_mix().unwrap();
    let mut rows: Vec<(String, Residues)> = Vec::new();
    for &(src, _) in QC_PROGRAMS {
        let prog = data(&mut vm, src).unwrap();
        let residual = project::first(&mut vm, &QC, prog).unwrap();
        rows.push((format!("QC P1  {src}"), residues(&text(&mut vm, residual))));
    }
    let js = crate::parallel::map(JS_CORPUS, |&(src, _)| {
        let mut vm = js_vm();
        let ast = js::source(&mut vm, src, "test.js").unwrap_or_else(|e| panic!("JS parse on `{src}`: {e}"));
        let residual = project::first(&mut vm, &project::JS_INTERP, ast).unwrap_or_else(|e| panic!("JS P1 on `{src}`: {e}"));
        (format!("JS P1  {src}"), residues(&text(&mut vm, residual)))
    });
    rows.extend(js);
    let js2 = crate::parallel::map(JS_CORPUS, |&(src, _)| {
        let mut vm = js2_vm();
        let ast = js::source(&mut vm, src, "test.js").unwrap_or_else(|e| panic!("JS2 parse on `{src}`: {e}"));
        let residual = project::first(&mut vm, &project::JS2_INTERP, ast).unwrap_or_else(|e| panic!("JS2 P1 on `{src}`: {e}"));
        (format!("JS2 P1 {src}"), residues(&text(&mut vm, residual)))
    });
    rows.extend(js2);
    let lua = crate::parallel::map(&awfy_names(), |name| {
        let p1 = awfy_residual_text(Projection::First, name);
        let p2 = awfy_residual_text(Projection::Second, name);
        (name.clone(), p1, p2)
    });
    for (name, p1, p2) in lua {
        let p1 = p1.unwrap_or_else(|e| panic!("Lua P1 residual text on {name}: {}", e.lines().next().unwrap_or("")));
        let p2 = p2.unwrap_or_else(|e| panic!("Lua P2 residual text on {name}: {}", e.lines().next().unwrap_or("")));
        if let Some((at, p1_excerpt, p2_excerpt)) = first_text_mismatch(&p1, &p2) {
            panic!("Lua P2 residual differs from P1 at byte {at} on {name}; P1 {p1_excerpt:?}, P2 {p2_excerpt:?}");
        }
        rows.push((format!("Lua P1  {name}"), residues(&p1)));
        rows.push((format!("Lua P2  {name}"), residues(&p2)));
    }
    let lines: Vec<String> = rows.iter().map(|(label, r)| format!("{label}: {} typed residues {:?}", r.total, r.by_op)).collect();
    eprintln!("typed residues per residual (generic operations on statically typed operands):\n{}", lines.join("\n"));
    let total: usize = rows.iter().map(|(_, r)| r.total).sum();
    assert_eq!(total, 0, "the residuals keep {total} typed residues (generic operations on statically typed operands)");
}

}

#[cfg(test)]
mod typed_residue_tests {
    use super::{residues, try_residues};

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
        assert_eq!(residues("(for (i (start) n) (+ 1 2))").total, 1);
        assert_eq!(residues("(for (i 1 n (step)) (+ i 1))").total, 0);
    }

    #[test]
    fn quoted_set_does_not_assign_runtime_bindings() {
        assert_eq!(residues("(let ((x 1)) '(set! x 2) (+ x 2))").total, 1);
        assert_eq!(residues("(let ((x 1)) (quote (set! x 2)) (+ x 2))").total, 1);
    }

    #[test]
    fn string_literals_are_typed_data_and_malformed_text_is_rejected() {
        assert_eq!(residues("(+ \"(set! x 1)\" \"a\\\"b\")").total, 1);
        assert!(try_residues("(+ 1 2").is_err());
        assert!(try_residues("\"unterminated").is_err());
    }
}
