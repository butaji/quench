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
use super::typed::{Residues, try_residues};

laws! {

/// The typed residues of a residual: each generic operation (`GENERIC_OPS`) whose operands all
/// have a statically known type, that is, a literal, a binding of a literal or of a typed-result
/// operation (never assigned with `set!`), or a typed-result operation itself. Such an operation
/// should be the typed operation the interpreter's facts give, not the universal one.
pub(crate) fn residues(text: &str) -> Residues {
    try_residues(text).unwrap_or_else(|e| panic!("typed residue parse: {e}"))
}

/// The JS interpreter's first projection on one program: its value, the instruction count of the
/// residual (its chunk and nested functions) and the residual's text.
pub(crate) fn eval_p1_counted(vm: &mut Vm, src: &str) -> Result<(Value, usize, String), String> {
    eval_p1(vm, src, instructions)
}

// Projection validation runs the same residual without requesting an instruction count.
fn eval_p1<T>(vm: &mut Vm, src: &str, inspect: impl FnOnce(&Proto) -> T) -> Result<(Value, T, String), String> {
    let ast = js::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let residual = project::first(vm, &project::JS_INTERP, ast)?;
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = boot::residual(vm, residual, "test.js").map_err(|e| format!("{e}\n{shown_text}"))?;
    let info = inspect(&proto);
    call(vm, "ji-install-caller", &[])?;
    let res = boot::run(vm, proto).map_err(|e| format!("{}\n{shown_text}", e))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), info, shown_text))
}

pub(crate) fn js_vm() -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    js::open(&mut vm);
    let srcs = js::sources().expect("read the JS sources");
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

fn js_direct_str(vm: &mut Vm, src: &str) -> Result<String, String> {
    eval_direct(vm, src).map(|v| val_str(vm, v))
}

/// The first projection of js-interp against the JS direct compiler, per program: the value
/// equals direct interpretation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js_first_projection() {
    let kind = "js";
    let outcomes = crate::parallel::map(JS_CORPUS, |&(src, want)| {
        let mut vm = js_vm();
        let direct = match js_direct_str(&mut vm, src) {
            Ok(v) => v,
            Err(e) => return (None, vec![format!("{kind} direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))]),
        };
        if direct != want {
            return (None, vec![format!("{kind} direct gives {direct} on `{src}`, want {want}")]);
        }
        let p1 = match js_p1(src) {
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
    let declarations = vm.get_global("SIG-LIST");
    if vm.items(declarations).is_empty() {
        return Err("missing binding-time declarations".into());
    }
    let text = call(vm, "bt-violations-text", &[])?;
    let bytes = vm.str_bytes(text).ok_or("missing binding-time diagnostics")?;
    Ok(String::from_utf8_lossy(bytes).lines().map(str::to_string).collect())
}

#[law]
fn missing_binding_time_declarations_fail_validation() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let prog = data(&mut vm, "(define (identity x) x)").unwrap();
    vm.root_forever(prog);
    let svals = list(&mut vm, &[Value::int(1)]);
    let err = bt_violation_lines(&mut vm, prog, "identity", svals, "test").unwrap_err();
    assert_eq!(err, "missing binding-time declarations");
}

#[law]
fn ordinary_arguments_are_not_dynamic_program_text() {
    let (mut vm, _) = vm_with_mix().unwrap();
    for (source, expected) in [("ji-direct-eval", Value::TRUE), ("ji-copy-data-props-loop", Value::FALSE)] {
        let root = boot::datum(&mut vm, format!(r#"("intrinsic" nil "es-arg" "{source}")"#).as_bytes());
        assert_eq!(call(&mut vm, "bt-text-root?", &[root]).unwrap(), expected);
    }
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
fn report_bt_roots(vm: &mut Vm, violations: usize) -> usize {
    let g = vm.get_global("BT-ROOTS");
    let text = String::from_utf8_lossy(vm.str_bytes(g).expect("missing binding-time root report")).into_owned();
    // (class, function, reason, term) -> count
    let mut counts = std::collections::BTreeMap::<(String, String, String, String), usize>::new();
    let mut stat = 0usize;
    let mut text_n = 0usize;
    for line in text.lines() {
        let (head, class) = line.rsplit_once('\t').expect("missing binding-time root class");
        assert!(matches!(class, "text" | "static"), "unknown root class {class}");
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
    assert_eq!(stat + text_n, violations, "each binding-time violation must have a root");
    let mut rows: Vec<((String, String, String, String), usize)> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    let line = |((c, f, k, t), n): &((String, String, String, String), usize)| format!("{n:>4}  {c}  {f}  [{k}]  {t}\n");
    let all: String = rows.iter().map(line).collect();
    if let Err(e) = std::fs::write("/tmp/bt-roots.txt", &all) {
        eprintln!("cannot write /tmp/bt-roots.txt: {e}");
    }
    let top: String = rows.iter().filter(|r| r.0 .0 == "static").take(15).map(line).collect();
    eprintln!("static-path violations: {stat}\ndynamic-text variants: {text_n} (roots in direct eval or parsed runtime source)\ntop 15 static-path roots:\n{top}");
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
    let stat = report_bt_roots(&mut vm, lines.len());
    assert!(stat == 0, "{stat} static-path binding-time violations in js-interp's declarations");
}

/// Static syntax and lexical layout must survive every reachable QC walker.
#[law]
fn qc_binding_time_types() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let program = data(&mut vm, QC_PROGRAMS[0].0).unwrap();
    vm.root_forever(program);
    let interp = data(&mut vm, &QC_INTERP).unwrap();
    vm.root_forever(interp);
    let svals = list(&mut vm, &[program]);
    let lines = bt_violation_lines(&mut vm, interp, QC.program, svals, QC.name).unwrap();
    assert!(lines.is_empty(), "QC binding-time violations\n{}", lines.join("\n"));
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
    check_js_projections(JS_CORPUS);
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

/// Every source goes through the host interpreter, mix(interpreter, source)
/// and cogen(interpreter)(source). Only the compiler is shared between scripts.
/// The generated code runs in a reset realm with the same host setup as P1.
fn check_js_projections(corpus: &[(&str, &str)]) {
    let interp = &project::JS_INTERP;
    let compiler = project::compiler(interp).expect("cogen(js-interp)");
    let first = crate::parallel::map(corpus, |&(src, want)| {
        let direct = js_direct_str(&mut js_vm(), src).unwrap_or_else(|e| panic!("direct on {src}: {e}"));
        assert_eq!(direct, want, "direct on {src}");
        let mut vm = js_vm();
        let (value, (), code) = eval_p1(&mut vm, src, |_| ()).unwrap_or_else(|e| panic!("P1 on {src}: {e}"));
        assert_eq!(val_str(&mut vm, value), want, "P1 on {src}");
        code
    });
    let mut vm = js_vm();
    let compile = pinned(&mut vm, |vm, r| project::load_blocks(vm, r, &compiler.blocks, "jsc"));
    for (&(src, want), p1) in corpus.iter().zip(first) {
        vm.rooted(|vm, r| {
            call(vm, "es-realm-reset", &[]).expect("reset JS realm");
            let ast = js::source(vm, src, "test.js").expect("parse");
            let ast = r.push(vm, ast);
            let residual = project::generate(vm, r, compile, ast, interp.name).unwrap_or_else(|e| panic!("P2 on {src}: {e}"));
            let residual = r.push(vm, residual);
            let p2 = text(vm, residual);
            if let Some((at, a, b)) = first_text_mismatch(&p1, &p2) {
                panic!("P1 and P2 differ at byte {at} on {src}, P1 {a:?}, P2 {b:?}");
            }
            // Equal residual text makes this a check of both projections.
            let typed = residues(&p2);
            assert_eq!(typed.total, 0, "typed residues on {src}: {:?}", typed.by_op);
            let proto = boot::residual(vm, residual, "test.js").expect("compile P2");
            call(vm, "ji-install-caller", &[]).expect("install JS caller");
            let values = boot::run(vm, proto).unwrap_or_else(|e| panic!("P2 run on {src}: {e}"));
            assert_eq!(val_str(vm, values.first().copied().unwrap_or(Value::NIL)), want, "P2 on {src}");
        });
    }
}

const JS_DYN: &[(&str, &str)] = &[
    (r#"let x = 1; let result = 'miss'; try { eval('var x = 2'); } catch (e) { result = e.name; } result + ':' + x;"#, "SyntaxError:1"),
    ("function f(){let x=2; const read=()=>x; eval('x=7'); return read();} f();", "7"),
    ("function f(){let x=2; const read=eval('()=>x'); x=8; return read();} f();", "8"),
    ("function f(){let x={}; return eval(x)===x;} f();", "true"),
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

const JS_CLASS: &[(&str, &str)] = &[
    ("let C=9; let r; { let read=()=>C; class C {} r=read()===C; } r && C===9;", "true"),
    ("function* g(){ let read=()=>C; yield 1; class C {} yield read()===C; } [...g()].join(',');", "1,true"),
    ("function* g(){ for(let i of [1]) { class C {} yield typeof C; } } g().next().value;", "function"),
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

/// Suspended declarations must initialize the cells captured at scope entry.
#[law]
fn js_generator_scopes() {
    check_js_projections(&[
        ("let n=0; function* g(){using x={[Symbol.dispose](){n++;}}; yield n;} let it=g(); let before=it.next().value; it.next(); it.next(); before+':'+n;", "0:1"),
        ("function* g(){let x=7; for(let y of [0]){let x=x; yield x;}} let r=false; try{g().next();} catch(e){r=e instanceof ReferenceError;} r;", "true"),
        ("function* g(){let x=9; for(let i of [1,2]){let x=i; yield x;} yield x;} [...g()].join(',');", "1,2,9"),
        ("function* g(){let x=9; try {const x=yield 1; yield x;} finally {yield x;} } let a=g(); a.next(); a.next(4).value+':'+a.next().value;", "4:9"),
        ("function* g(){let x=9; try {throw 3;} catch(x){yield x;} yield x;} [...g()].join(',');", "3,9"),
        ("function* g(){let i=0; while(i<2){let n=++i; yield ()=>n;}} let a=[...g()]; a[0]()+':'+a[1]();", "1:2"),
        ("function* g(){let f=()=>x; const x=yield 1; return f();} let a=g(),b=g(); a.next(); b.next(); a.next(4).value+b.next(5).value;", "9"),
        ("function* g(){for(let i of [1,2]){let n=yield i; yield n+i;}} let a=g(); a.next(); a.next(4).value+':'+a.next().value;", "5:2"),
    ]);
}

#[law]
fn js_parameter_and_completion_scopes() {
    check_js_projections(&[
        ("function f({x},...r){{function x(){} function r(){}}return x+r[0];} f({x:7},2);", "9"),
        ("function f(a){{function arguments(){}} return arguments[0];} f(6);", "6"),
        ("function f(x){{function y(){return x;}}return y();} f(4);", "4"),
        ("function f(x){eval('var y=x+1'); return ()=>y;} const a=f(1), b=f(6); a()+':'+b();", "2:7"),
        ("function f(x){x++;return arguments[0];} function g(x=0){x++;return arguments[0];} f(3)+':'+g(3);", "4:3"),
        ("let f=({x},...rest)=>()=>++x+rest.length; let a=f({x:1},0), b=f({x:7}); a()+':'+b()+':'+a();", "3:8:4"),
        ("function f(x){ {function x(){return 0;}} return x; } f(7);", "7"),
        ("let log=''; function f(){try{return 4;}catch(e){log+='C';}finally{log+='F';}} f()+log;", "4F"),
        ("function f(){try{throw 1;}catch(e){return e+1;}finally{return 9;}} f();", "9"),
        ("let x=0; try{try{throw 2;}finally{x=3;}}catch(e){x+=e;} x;", "5"),
    ]);
}

const JS_FEATURES: &[(&str, &str)] = &[
    (r#"var target = 0; let result = 0; { const base = 10; function target({ a: [x = base, ...rest] }) { const n = x + rest.length; try { n = 0; } catch (e) { return n + ':' + e.name; } } result = target({ a: [undefined, 1, 2] }); } result + ':' + typeof target;"#, "12:TypeError:function"),
    ("let x=9; let r; try { let f=()=>x; let x=3; r=f(); } finally { let f=()=>x; let x=4; r+=f(); } r+x;", "16"),
    ("function f(){let e=8; let r; try{throw 2;}catch(e){r=e;} return r+e;} f();", "10"),
    ("let y=7; let r=false; try {for(let x=y,y=2;false;){} } catch(e){r=e instanceof ReferenceError;} r;", "true"),
    ("let x=9; let r=0; for(const [x] of [[1]]){for(const [x]=[4];;){try{x=5;}catch(e){r=x;} break;}} r+x;", "13"),
    ("let x = 9; let f = []; for (let x of [1, 2]) f.push(() => x); x * 100 + f[0]() * 10 + f[1]();", "912"),
    ("let x = 9; for (let x in {a: 1}) {} x;", "9"),
    ("let x = 9; let s = 0; for (const [x] of [[1], [2]]) { try { x = 3; } catch (e) { s += x; } } s + x;", "12"),
    ("let n = 0; switch (1) { case 1: const [a] = [7]; case 2: try { a = 9; } catch (e) { n = a; } } n;", "7"),
    ("let n; switch (1) { case 1: n = f(); break; case 2: function f(){return g();} function g(){return 8;} } n;", "8"),
    ("let eq; { let before = fn; function fn() {} eq = before === fn; } eq;", "true"),
    ("let x, y; [, x, , y] = [1, 2, 3, 4]; x + y;", "6"),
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

#[law]
fn js_dynamic() {
    check_js_projections(JS_DYN);
}

#[law]
fn js_classes() {
    check_js_projections(JS_CLASS);
}

#[law]
fn js_features() {
    check_js_projections(JS_FEATURES);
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
    fn residue_facts_follow_lexical_bindings_and_ignore_quoted_code() {
        assert_eq!(residues("(let ((x 1)) (fn (x) (set! x 2)) (+ x 3))").total, 1);
        assert_eq!(residues("(let ((x 1)) (+ x 3) (fn () (set! x 2)))").total, 0);
        assert_eq!(residues("(let ((x 1)) '(set! x (+ 2 3)) (+ x 4))").total, 1);
        assert_eq!(residues("(for (i start n step) (+ 1 2) (+ i 1))").total, 1);
        assert_eq!(residues("(+ (int+ 1 2) (float/ 3 4))").total, 1);
    }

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
