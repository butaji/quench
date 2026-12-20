//! Jones optimality, per Futamura projection: the residual of mix on an interpreter with a static
//! program has no interpretive overhead, so it is as good as the program compiled directly. The
//! first projection is the program (qc-interp, js-interp, lua-interp run as residuals); the second
//! is a compiler whose output is the first projection's. `qx laws jones/`.

use super::*;
use super::lua_tests::{Memo, Outcome, Program, Projection, awfy_names, awfy_residual_text, corpus_names, report_awfy, run_program};
use super::project::{self, Interpreter, QC_INTERP as QC};
use super::tests::{QC_INTERP, QC_PROGRAMS, generate, load_residual, run, specialize, third_projection_gaps};
use crate::block::{Atom, Blocks, Ref};
use crate::qc::reader::read_all;
use std::collections::HashSet;
use crate::js;
use crate::laws;
use super::typed::{Residues, try_residues};

/// The direct run of a corpus program, made once per process: the corpus checks share it.
static JS_DIRECT: super::lua_tests::Memo<Result<String, String>> = super::lua_tests::Memo::new();

fn js_direct_memo(src: &str) -> Result<String, String> {
    JS_DIRECT.get(format!("js:{src}"), || js_direct_str(&mut js_vm(), src))
}

laws! {

/// The typed residues of a residual: each generic operation (`GENERIC_OPS`) whose operands all
/// have a statically known type, that is, a literal, a binding of a literal or of a typed-result
/// operation (never assigned with `set!`), or a typed-result operation itself. Such an operation
/// should be the typed operation the interpreter's facts give, not the universal one.
pub(crate) fn residues(text: &str) -> Residues {
    try_residues(text).unwrap_or_else(|e| panic!("typed residue parse: {e}"))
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
    let res = boot::run(vm, proto).map_err(|e| format!("{}\n{shown_text}", e))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), info, shown_text))
}

thread_local! {
    /// The JS VMs this thread has finished with: each is reset to a fresh realm when leased again.
    static JS_VMS: std::cell::RefCell<Vec<Vm>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A JS VM leased from this thread's pool (`js_vm`); it returns to the pool when dropped, unless
/// the thread is panicking, when its state is not trusted.
pub(crate) struct JsVm(Option<Vm>);

impl std::ops::Deref for JsVm {
    type Target = Vm;
    fn deref(&self) -> &Vm {
        self.0.as_ref().expect("a leased JS VM")
    }
}

impl std::ops::DerefMut for JsVm {
    fn deref_mut(&mut self) -> &mut Vm {
        self.0.as_mut().expect("a leased JS VM")
    }
}

impl Drop for JsVm {
    fn drop(&mut self) {
        if let Some(vm) = self.0.take().filter(|_| !std::thread::panicking()) {
            let _ = JS_VMS.try_with(|pool| pool.borrow_mut().push(vm));
        }
    }
}

/// A JS VM in a fresh realm with mix and the JS runtime loaded: a VM this thread has finished
/// with, reset, or else a new one. Building one costs far more than resetting it.
pub(crate) fn js_vm() -> JsVm {
    if let Some(mut vm) = JS_VMS.with(|pool| pool.borrow_mut().pop()) {
        call(&mut vm, "es-realm-reset", &[]).expect("reset JS realm");
        return JsVm(Some(vm));
    }
    JsVm(Some(fresh_js_vm()))
}

/// A JS VM built in a fresh realm, never leased: what a reset one must behave like.
fn fresh_js_vm() -> Vm {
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

/// Each program owns its expected value and the instruction limit
/// frozen when js-compile was retired. Never raise a limit.
const JS_CORPUS: &[(&str, &str, usize)] = &[
    ("1 + 2 * 3;", "7", 4),
    ("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10);", "55", 27),
    ("function make(n) { return () => { n = n + 1; return n; }; } let inc = make(5); inc(); inc();", "7", 27),
    ("let o = { a: 1 }; o.b = 2; let arr = [10, 20, 30]; o.a + o.b + arr[1] + arr.length;", "26", 34),
    ("let add = (x, y) => x + y; add(3, 4);", "7", 14),
    ("let s = 0; for (let i = 1; i <= 5; i++) { s += i; } s;", "15", 18),
    ("let c = 0; while (c < 10) { c++; if (c === 4) break; } c;", "4", 14),
    ("function sum(n) { let s = 0; let i = 0; while (i < n) { i = i + 1; s = s + i; } return s; } sum(100);", "5050", 28),
    ("let arr = [1, 2, 3, 4]; let t = 0; for (let i = 0; i < arr.length; i++) { t += arr[i]; } t;", "10", 36),
    ("let o = {}; for (let i = 0; i < 3; i++) { o[i] = i * i; } o[2] + o[1];", "5", 34),
    ("let p = { x: { y: 5 } }; p.x.y * 2;", "10", 24),
    ("function counter() { let n = 0; return () => { n = n + 1; return n; }; } let k = counter(); k(); k(); k();", "3", 32),
    ("try { throw 42; } catch (e) { e + 1; }", "43", 13),
    ("function f(x) { try { if (x < 0) throw 'neg'; return 'ok'; } catch (e) { return e; } } f(-1) + f(1);", "negok", 39),
    ("let x = 5; x > 3 ? 'big' : 'small';", "big", 8),
    ("class A { x = 1; } new A().x;", "1", 8),
    ("class A { x = 1; y = this.x + 1; } new A().y;", "2", 8),
    ("class A { static s = 3; } A.s;", "3", 3),
    ("class A { #p = 4; get p() { return this.#p; } } new A().p;", "4", 8),
    ("class A { ['k'] = 5 } new A().k;", "5", 8),
];

fn js_semantic_cases() -> Vec<(&'static str, &'static str)> {
    JS_CORPUS.iter().map(|&(src, want, _)| (src, want)).collect()
}

// Keep cost collection opt-in even when projection laws run first or alone.
// A validation memo has no instruction count and cannot satisfy a cost query.
type JsProjection<T> = Result<(String, T, String), String>;
static JS_VALIDATION: Memo<JsProjection<()>> = Memo::new();
static JS_COST: Memo<JsProjection<usize>> = Memo::new();

fn js_p1<T: Clone>(src: &str, memo: &Memo<JsProjection<T>>, inspect: impl FnOnce(&Proto) -> T) -> JsProjection<T> {
    memo.get(format!("js:{src}"), || {
        let mut vm = js_vm();
        eval_p1(&mut vm, src, inspect).map(|(v, info, text)| (val_str(&mut vm, v), info, text))
    })
}

fn js_direct_str(vm: &mut Vm, src: &str) -> Result<String, String> {
    eval_direct(vm, src).map(|v| val_str(vm, v))
}

/// The JS programs' first projections against the direct compiler, one outcome per program: the
/// row it prints (None when a run fails), its failures, and whether its residual is over
/// the frozen direct bound.
fn js_first_outcomes() -> Vec<(Option<String>, Vec<String>, bool)> {
    let kind = "js";
    crate::parallel::map(JS_CORPUS, |&(src, want, jc)| {
        let direct = match js_direct_memo(src) {
            Ok(v) => v,
            Err(e) => return (None, vec![format!("{kind} direct failed on `{src}`: {}", e.lines().next().unwrap_or(""))], false),
        };
        if direct != want {
            return (None, vec![format!("{kind} direct gives {direct} on `{src}`, want {want}")], false);
        }
        let p1 = match js_p1(src, &JS_COST, instructions) {
            Ok(p1) => p1,
            Err(e) => return (None, vec![format!("{kind} P1 failed on `{src}`: {}", e.lines().next().unwrap_or(""))], false),
        };
        let mut bad = Vec::new();
        if p1.0 != direct {
            bad.push(format!("{kind} P1 gives {} on `{src}`, direct {direct}", p1.0));
        }
        let over = p1.1 > jc;
        if over {
            bad.push(format!("{kind} P1 {} > direct bound {jc} on `{src}`", p1.1));
        }
        let row = format!("P1 {:>6}  bound {:>6}  ratio {:>6.2}  {src}", p1.1, jc, p1.1 as f64 / jc.max(1) as f64);
        (Some(row), bad, over)
    })
}

/// The first projection of js-interp against the JS direct compiler, per program: the value
/// equals direct interpretation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js_first_projection() {
    let kind = "js";
    let outcomes = js_first_outcomes();
    let rows: Vec<String> = outcomes.iter().filter_map(|(row, _, _)| row.clone()).collect();
    let bad: Vec<String> = outcomes.into_iter().flat_map(|(_, bad, _)| bad).collect();
    eprintln!("{kind} first projection, instructions (residual vs direct bound):\n{}", rows.join("\n"));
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
    let declarations = call(vm, "bt-declarations", &[])?;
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

#[law]
fn binding_report_keeps_declared_accessor_calls() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let prog = data(&mut vm, r#"
        (define (entry s) (second (list s (table))))
        (define (second xs) (get xs 2))
        (define BT-SIGS '(("second" S)))
    "#).unwrap();
    vm.root_forever(prog);
    let svals = list(&mut vm, &[Value::int(1)]);
    let lines = bt_violation_lines(&mut vm, prog, "entry", svals, "test").unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("second@D.xs <- entry"), "{lines:?}");
}

/// The source of a boxed slot and the operation that requires it at
/// runtime must both survive forwarding through a static parameter.
#[law]
fn binding_report_names_boxing_consumer() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let prog = data(&mut vm, r#"
        (define BT-SIGS '(("publish" S)))
        (define (entry s) (let ((c (cell s))) (publish c)))
        (define (publish binding) (list binding (table)))
    "#).unwrap();
    vm.root_forever(prog);
    let svals = list(&mut vm, &[Value::int(1)]);
    let lines = bt_violation_lines(&mut vm, prog, "entry", svals, "test").unwrap();
    let roots = vm.get_global("BT-ROOTS");
    let report = std::str::from_utf8(vm.str_bytes(roots).unwrap()).unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(report.lines().count(), lines.len());
    assert!(report.lines().any(|r| r == "entry\tboxed\tc in (publish c)\tstatic"), "{report}");
    assert!(report.lines().any(|r| r == "publish\tboxed\tbinding in (list binding (table))\tstatic"), "{report}");
}

/// Two calls can share a division without sharing the source of their
/// dynamic arguments. The compiler must preserve both explanations even
/// when the first argument was parsed at runtime.
#[law]
fn binding_report_tracks_call_site_origins() {
    let (mut vm, _) = vm_with_mix().unwrap();
    for body in ["(list (sink js-parse) (sink (table)))", "(list (sink (table)) (sink js-parse))"] {
        let program = format!(r#"
            (define BT-SIGS '(("sink" S)))
            (define (sink x) x)
            (define (entry s) {body})
        "#);
        let prog = data(&mut vm, &program).unwrap();
        vm.root_forever(prog);
        let svals = list(&mut vm, &[Value::int(1)]);
        let lines = bt_violation_lines(&mut vm, prog, "entry", svals, "test").unwrap();
        let roots = vm.get_global("BT-ROOTS");
        let report = std::str::from_utf8(vm.str_bytes(roots).unwrap()).unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(report.lines().count(), lines.len());
        for (line, root) in lines.iter().zip(report.lines()) {
            let class = if line.ends_with(": js-parse") { "text" } else { "static" };
            assert_eq!(root.rsplit_once('\t').unwrap().1, class, "{line} from {root}");
        }
    }
}

/// A static witness must propagate through shared, unannotated callers.
/// A separate division can also contribute to the same displayed row.
#[law]
fn binding_report_merges_forwarded_origins() {
    let (mut vm, _) = vm_with_mix().unwrap();
    for (body, expected) in [
        ("(list (pass s js-parse) (pass s (table)))", "static"),
        ("(list (pass s (table)) (pass s js-parse))", "static"),
        ("(list (pass s js-parse) (pass (table) (table)))", "static"),
        ("(list (pass (table) (table)) (pass s js-parse))", "static"),
        ("(pass s js-parse)", "text"),
        // A dynamic flag keeps the recursive edge live.
        ("(pass (table) js-parse)", "text"),
        ("(list (pass (table) js-parse) (pass (table) (table)))", "static"),
    ] {
        let program = format!(r#"
            (define BT-SIGS '(("sink" S)))
            (define (sink x) x)
            (define (forward flag x) (if flag (sink x) (forward #t x)))
            (define (pass flag x) (forward flag x))
            (define (entry s) {body})
        "#);
        let prog = data(&mut vm, &program).unwrap();
        vm.root_forever(prog);
        let svals = list(&mut vm, &[Value::int(1)]);
        let lines = bt_violation_lines(&mut vm, prog, "entry", svals, "test").unwrap();
        let roots = vm.get_global("BT-ROOTS");
        let report = std::str::from_utf8(vm.str_bytes(roots).unwrap()).unwrap();
        assert_eq!(lines.len(), 1, "{body}: {lines:?}");
        assert_eq!(report.lines().count(), 1);
        assert_eq!(report.trim_end().rsplit_once('\t').unwrap().1, expected, "{body}: {report}");
    }
}

#[law]
fn resolver_merges_declarations_only_within_a_program() {
    let (mut vm, _) = vm_with_mix().unwrap();
    let source = r#"
        (define STRUCTURAL '("walk" ("visit" 1)))
        (define MEMOIZED '("first"))
        (define STRUCTURAL '(("visit" 2) "descend"))
        (define MEMOIZED '("second"))
    "#;
    for (program, populated) in [(source, true), ("(define (identity x) x)", false)] {
        let forms = data(&mut vm, program).unwrap();
        call(&mut vm, "collect", &[forms]).unwrap();
        for (group, name, expected) in [
            ("STRUCTURAL", "walk", Value::TRUE),
            ("STRUCTURAL", "visit", Value::int(2)),
            ("STRUCTURAL", "descend", Value::TRUE),
            ("MEMOIZED", "first", Value::TRUE),
            ("MEMOIZED", "second", Value::TRUE),
        ] {
            let group = vm.string(group.as_bytes());
            let name = vm.string(name.as_bytes());
            let value = call(&mut vm, "declared", &[group, name]).unwrap();
            assert_eq!(value, if populated { expected } else { Value::NIL });
        }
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

/// Signature errors have no source node. They still need one root per
/// diagnostic and must disappear on the next analysis in the same VM.
#[law]
fn binding_report_is_local_to_one_analysis() {
    let (mut vm, _) = vm_with_mix().unwrap();
    for (declarations, expected) in [
        (r#"(("missing" S) ("identity" S X))"#, &[
            "BT-SIGS: no function missing",
            "BT-SIGS: identity declares 2 parameters, has 1",
            "BT-SIGS: identity entry 2 is not S or D",
        ][..]),
        (r#"(("identity" S))"#, &[][..]),
    ] {
        let source = format!("(define BT-SIGS '{declarations}) (define (identity x) x)");
        let prog = data(&mut vm, &source).unwrap();
        vm.root_forever(prog);
        let svals = list(&mut vm, &[Value::int(1)]);
        let lines = bt_violation_lines(&mut vm, prog, "identity", svals, "test").unwrap();
        assert_eq!(lines, expected);
        let roots = vm.get_global("BT-ROOTS");
        assert_eq!(vm.str_bytes(roots).unwrap(), b"BT-SIGS\tsignature\t\tstatic\n".repeat(expected.len()));
    }
}

/// The cause graph of the last analysis (mix-bta.qc's BT-ROOTS, one line a violation: its root's
/// function, reason, term and class). Counts each displayed row once. A static caller takes
/// precedence over dynamic text when callers share a row. Prints the top 15 roots and writes every root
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
    let (src, _, _) = JS_CORPUS[0];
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
    check_js_projections(&js_semantic_cases());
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
    let gaps = js_projection_gaps(corpus);
    assert!(gaps.is_empty(), "{} JS projection failures:\n{}", gaps.len(), gaps.iter().map(|(_, m)| m.as_str()).collect::<Vec<_>>().join("\n"));
}

/// The JS projections' failures on `corpus`, each tagged: "equiv" when P2's residual text is not
/// P1's, "typed" when P2 keeps typed residues, "run" when P2 does not give the expected value.
fn js_projection_gaps(corpus: &[(&str, &str)]) -> Vec<(&'static str, String)> {
    let interp = &project::JS_INTERP;
    let compiler = project::compiler(interp, &crate::qc::algebra::source).expect("cogen(js-interp)");
    let first = crate::parallel::map(corpus, |&(src, want)| {
        let direct = js_direct_memo(src).unwrap_or_else(|e| panic!("direct on {src}: {e}"));
        assert_eq!(direct, want, "direct on {src}");
        let (value, (), code) = js_p1(src, &JS_VALIDATION, |_| ()).unwrap_or_else(|e| panic!("P1 on {src}: {e}"));
        assert_eq!(value, want, "P1 on {src}");
        code
    });
    let mut vm = js_vm();
    let compile = pinned(&mut vm, |vm, r| project::load_blocks(vm, r, &compiler.blocks, "jsc"));
    let mut gaps = Vec::new();
    for (&(src, want), p1) in corpus.iter().zip(first) {
        vm.rooted(|vm, r| {
            call(vm, "es-realm-reset", &[]).expect("reset JS realm");
            let ast = js::source(vm, src, "test.js").expect("parse");
            let ast = r.push(vm, ast);
            let residual = match project::generate(vm, r, compile, ast, interp.name) {
                Ok(residual) => r.push(vm, residual),
                Err(e) => return gaps.push(("run", format!("P2 on {src}: {e}"))),
            };
            let p2 = text(vm, residual);
            if let Some((at, a, b)) = first_text_mismatch(&p1, &p2) {
                gaps.push(("equiv", format!("P1 and P2 differ at byte {at} on {src}, P1 {a:?}, P2 {b:?}")));
            }
            // Equal residual text makes this a check of both projections.
            let typed = residues(&p2);
            if typed.total != 0 {
                gaps.push(("typed", format!("typed residues on {src}: {:?}, first expression {}", typed.by_op, typed.first)));
            }
            let proto = match boot::residual(vm, residual, "test.js") {
                Ok(proto) => proto,
                Err(e) => return gaps.push(("run", format!("compile P2 on {src}: {e}"))),
            };
            match boot::run(vm, proto) {
                Ok(values) => {
                    let got = val_str(vm, values.first().copied().unwrap_or(Value::NIL));
                    if got != want {
                        gaps.push(("run", format!("P2 gives {got} on {src}, want {want}")));
                    }
                }
                Err(e) => gaps.push(("run", format!("P2 run on {src}: {e}"))),
            }
        });
    }
    gaps
}

#[law]
fn js_eval_bindings_belong_to_each_activation() {
    check_js_projections(&[
        ("function* g(n){eval('var x=n');yield ()=>x;yield ++x;} let a=g(2),b=g(8),f=a.next().value,h=b.next().value; a.next(); f()+':'+h()+':'+typeof x;", "3:8:undefined"),
        ("let f=n=>{eval('var x=n');return ()=>++x;};let a=f(1),b=f(5);a()+':'+b()+':'+a()+':'+typeof x;", "2:6:3:undefined"),
        ("let r=0;async function f(n){eval('var x=n');r=x;} f(7); r+':'+typeof x;", "7:undefined"),
        ("function* g(){'use strict';eval('var x=3');yield typeof x;} g().next().value;", "undefined"),
        ("function f(n=eval('var x=4; x')){return n+x;} f();", "8"),
    ]);
}

/// A failed ScriptDeclarationInstantiation cannot leave a lexical binding
/// behind. Exercise a second script in the very same realm on each path.
#[law]
fn js_script_preflight_precedes_publication() {
    for src in ["let pending;var held;", "let pending;function held(){}", "let pending;label:function held(){}"] {
        for projected in [false, true] {
            let mut vm = js_vm();
            js_direct_str(&mut vm, "let held=7;").unwrap();
            let result = if projected {
                let mut compiled = false;
                let result = eval_p1(&mut vm, src, |_| compiled = true);
                assert!(compiled, "preflight must run in the target realm for {src}");
                result.map(|(v, _, _)| v)
            } else {
                eval_direct(&mut vm, src)
            };
            assert!(result.is_err(), "accepted {src} (projected={projected})");
            assert_eq!(js_direct_str(&mut vm, "let pending=3;held+pending;").unwrap(), "10");
        }
    }
}

#[law]
fn js_script_lexicals_share_realm_storage() {
    check_js_projections(&[
        ("Object.defineProperty(globalThis,'bound',{value:1,writable:true,enumerable:true,configurable:false});(0,eval)('function bound(){return 8;}');bound()+':'+Object.getOwnPropertyDescriptor(globalThis,'bound').configurable;", "8:false"),
        ("Object.defineProperty(globalThis,'locked',{value:3,configurable:false});let err;try{(0,eval)('function locked(){}');}catch(e){err=e.name;}err+':'+locked;", "TypeError:3"),
        ("let x=1; if(true) function x(){} x;", "1"),
        ("let x=2; let r=$262.createRealm();r.global.f=()=>++x;let y=r.evalScript('let x=9;f()');x+':'+y+':'+r.evalScript('x');", "3:3:9"),
        ("let x=1; const read=()=>x; x++; let before=(0,eval)('x'); (0,eval)('x=9'); before+':'+read()+':'+x;", "2:9:9"),
        ("let {a,b:[c]}={a:2,b:[5]}; (0,eval)('a+=c'); a+':'+c;", "7:5"),
        ("let x=1;{let x=3; (0,eval)('x=8'); x++;} x+':'+delete x+':'+('x' in globalThis);", "8:false:false"),
        ("let r=false; try{(0,eval)('typeof x');}catch(e){r=e instanceof ReferenceError;} let x=1; r;", "true"),
        ("const [x]=[1];let caught=false;try{(0,eval)('x=4');}catch(e){caught=e instanceof TypeError;} caught&&x===1;", "true"),
        ("class C{} let get=()=>C; (0,eval)('C=7'); get();", "7"),
    ]);
}

#[law]
fn js_block_declarations_share_eval_scope() {
    check_js_projections(&[
        ("let r;{function f(){return 1;}r=f();function f(){return 2;}}r+':'+f();", "2:2"),
        ("let r;switch(1){case 1:let x=4;r=f;break;case 2:function f(){return x+g();}default:function g(){return 3;}}r();", "7"),
        ("function* g(){for(let i of [2,5]){yield f;function f(){return i;}}}let [a,b]=g();a()+':'+b();", "2:5"),
        ("function outer(){ {function f(){} try{eval('var f=4');}catch(e){return e instanceof SyntaxError;}}return false;} outer();", "true"),
        ("function outer(){switch(1){case 1:try{eval('var f');}catch(e){return e instanceof SyntaxError && f()===7;}break;case 2:function f(){return 7;}}return false;} outer();", "true"),
        ("function outer(){switch(1){case 1:try{eval('var x');}catch(e){return e instanceof SyntaxError;}break;case 2:let x;}return false;} outer();", "true"),
        ("function* g(){let x=3;yield 1;try{eval('var x');}catch(e){yield e instanceof SyntaxError;}} let a=g();a.next();a.next().value;", "true"),
        ("function* g(){function f(){return 2;}yield 1;eval('var f');yield f()===2;} let a=g();a.next();a.next().value;", "true"),
        ("function outer(){let val;{function a(){return b();}function b(){return 3;}val=a;}{function b(){return 9;}}return val()===3;}outer();", "true"),
    ]);
}

#[law]
fn js_parameter_addresses_preserve_scope_and_aliases() {
    check_js_projections(&[
        // Body vars copy initialized values while default closures retain the formals.
        ("function f({x},y=3,g=()=>x+y){var x,y;x++;y++;return x+y+':'+g();}f({x:2});", "7:5"),
        ("function f(x=4,g=()=>x){var x;eval('x=7');return x+':'+g();}f();", "7:4"),
        ("function f(x=1,g=()=>arguments){var arguments,x;return (arguments===g())+':'+x;}f();", "true:1"),
        ("function f(arguments=5,g=()=>arguments){var arguments;arguments++;return arguments+g();}f();", "11"),
        ("function* f(x=3,g=()=>x){var x;yield ++x+g();}f().next().value;", "7"),
        ("class C{constructor(x=4,g=()=>x){var x;this.v=++x+g();}}new C().v;", "9"),
        ("'use strict';function f(){let o=Object.freeze({});o.x=2;}let n;try{f()}catch(e){n=e.name};n;", "TypeError"),
        ("function f(){let o=Object.freeze({});o.x=2;return o.x;};String(f());", "undefined"),
        ("'use strict';function* g(){yield (()=>{missing=1;})();}let a;try{g().next()}catch(e){a=e.name};a;", "ReferenceError"),
        ("let x=4;function f(){x+=1;return x;};f()+x;", "10"),
        ("let log='';function g(){log+='g';return 7;}function f(){'use strict';using x={[Symbol.dispose](){log+='d';}};let a=()=>g();let n=a();log+='r';return n;};f()+':'+log;", "7:grd"),
        // Receiver, new.target and arguments share the activation prefix across closures.
        ("function F(x){this.y=()=>new.target===F&&this.x;this.x=x;};new F(7).y();", "7"),
        ("function* g(x){yield [this.x,arguments[0],new.target===undefined].join(':');};g.call({x:4},6).next().value;", "4:6:true"),
        ("class A{#x=5;*g(n){yield this.#x+n;yield (()=>this.#x)();}};[...new A().g(4)].join(':');", "9:5"),
        ("function* g(x){'use strict';let f=()=>arguments[0]+this.y;yield f()+x;};g.call({y:3},5).next().value;", "13"),
        ("let f=()=>{'use strict';return ()=>{absent=2;};};let v;try{f()()}catch(e){v=e.name};v;", "ReferenceError"),
        ("function f(x){return ()=>()=>this.a+x+arguments[0];};f.call({a:2},3)()();", "8"),
        ("let f=()=>{let x=8;return ()=>x;};f()();", "8"),
        ("function f(x){'use strict';return ()=>{let a={};Object.freeze(a);a.x=x;};}let v;try{f(1)()}catch(e){v=e.name};v;", "TypeError"),
        ("function f(x){return ()=>{eval('var y=2');return x+y;};};f(8)();", "10"),
        ("function* g(x){let a=()=>this.y;let b=(yield a())+x;return b+arguments[0];}let i=g.call({y:3},4);i.next().value+':'+i.next(5).value;", "3:13"),
        ("let f=({x:[a,b=a+1]},...rest)=>()=>a+b+rest[0];let g=f({x:[1]},3),h=f({x:[4]},5);g()+':'+h();", "6:14"),
        ("let add=(x,y)=>x+y;add(3,4);", "7"),
        ("function f(a,b,a){a+=b;return a+':'+arguments[0]+':'+arguments[2];}f(2,3,5);", "8:2:8"),
        ("function f(x){arguments[0]=4;return x++ + ':' + x + ':' + arguments[0];}f(1);", "4:5:5"),
        ("let f;let o={x:9,y:3};with(o){f=x=>x+y;}o.y=7;f(2);", "9"),
        ("let f=(x,y)=>x?.value+y;f({value:5},3);", "8"),
        ("function f(x){return (delete x)+':'+typeof x;}f(4);", "false:number"),
        ("function f(g,x){return g(x)+g(x+1);}f(a=>2*a,3);", "14"),
        ("function f(x,k){x[k]++;return x[k]+x.b;}f({a:2,b:4},'a');", "7"),
        ("function f(x){eval('x=8');return x;}f(1);", "8"),
        ("function f(x){x++;var y=x;return y+x;}f(2);", "6"),
        ("function f(x){return x ? x-1 : 0;}f(0);", "0"),
    ]);
}

#[law]
fn js_lexical_addresses_preserve_scope_and_captures() {
    check_js_projections(&[
        ("function f(n){var s=1;for(var i=0;i<n;i++)s+=i;return s;}f(4);", "7"),
        ("function f(x){var x=3,y=x+2,x;return arguments[0]+y;}f(1);", "8"),
        ("function f(a,g=()=>a){var a=7,b=2;return g()+a+b;}f(4);", "13"),
        ("function f(x){return ()=>{var x=3;var arguments=4;return x+arguments;};}f(9)();", "7"),
        ("function f(){var x=1;try{throw 3;}catch(x){var x=4;}return x;}f();", "1"),
        ("function f(n){let g=()=>s+n;if(n){var s=2;}return g();}f(5);", "7"),
        ("function f(a){let x=a+1;{const y=x+1;let a=y+2;x+=a;}return x+':'+a;}f(2);", "9:2"),
        ("function f(n){let s=0;for(let i=0,j=1;i<n;i++){let k=i+j;if(i===1)continue;s+=k;}return s;}f(4);", "8"),
        ("let fs=[];for(let i=0;i<3;i++){let x=i*10;fs.push(n=>{x+=n;return x+i;});}fs[0](2)+':'+fs[1](3)+':'+fs[0](4);", "2:14:6"),
        ("function make(x){let z=3;return y=>w=>x+y+z+w;}make(1)(2)(4);", "10"),
        ("function make(a){let b=2;return x=>{'use strict';let c=a+b;return c+x;};}make(4)(5);", "11"),
        ("function make(a){return a=>{let b=a+1;return ()=>b+a;};}make(5)(3)();", "7"),
        ("function make(a){let x=a;return ()=>{eval('var x=7');return x;};}make(1)();", "7"),
        ("function f(x){let y=x;{var z=2;}return y+z+x;}f(4);", "10"),
        ("function f(x){let g=()=>x;function x(){return 8;}return g()();}f(3);", "8"),
        ("function f(x){let g=()=>x;{let x=22;return g()+x;}}f(4);", "26"),
        ("function f(n){let x=y;let y=n;return x;}let r;try{f(1);}catch(e){r=e.name;}r;", "ReferenceError"),
        ("function f(x){const k=x;k++;return k;}let r;try{f(1);}catch(e){r=e.name;}r;", "TypeError"),
        ("'use strict';let n=0;for(let i=0;i<3;i++){n+=i;}n;", "3"),
        ("let x=9;for(let i=0;i<2;i++){const x=i+1;globalThis.r=()=>x;}x+':'+r();", "9:2"),
    ]);
}

#[law]
fn js_catch_addresses_preserve_completion_and_scope() {
    check_js_projections(&[
        ("function f(x){try{throw 2;}catch(e){return ()=>x+e;}}f(7)();", "9"),
        ("function f(x){let g;try{let x=6;throw x;}catch(x){let y=2;g=()=>x+y;}finally{x++;}return g()+':'+x;}f(3);", "8:4"),
        ("function f(k){try{throw {n:4};}catch({[k]:x,y=x+1}){let z=3;return ()=>x+y+z;}}f('n')();", "12"),
        ("let r;try{try{throw {};}catch({a=b,b=1}){r=a;}}catch(e){r=e.name;}r;", "ReferenceError"),
        ("function f(x){try{throw 2;}catch{let y=x+1;return y;}finally{x=0;}}f(7);", "8"),
        ("function f(x){try{return x;}finally{let y=x+1;return y;}}f(2);", "3"),
        ("function f(x){try{throw 1;}catch(x){return ()=>++x;}finally{x=9;}}let g=f(3);g()+':'+g();", "2:3"),
        ("let s=0;for(let i=0;i<4;i++){try{if(i===1)continue;if(i===3)break;throw i;}catch(e){s+=e;}finally{s+=10;}}s;", "42"),
        ("function* g(){try{yield 1;}catch({a,b=a+2}){yield a+b;}finally{yield 9;}}let t=g();t.next();t.throw({a:3}).value+':'+t.next().value;", "8:9"),
        ("function f(a){try{throw 2;}catch(e){var b=e;return a+b;}}f(5);", "7"),
    ]);
}

#[law]
fn js_script_functions_keep_live_bindings() {
    check_js_projections(&[
        ("function f(a){'use strict';return a(2);}f(n=>n+3);", "5"),
        ("function f(o){'use strict';return o.m(3);}f({v:2,m(n){return this.v+n;}});", "5"),
        ("function f(x){'use strict';return eval('x+1');}f(4);", "5"),
        ("function f(x){'use strict';try{return g(x);}catch(e){return x+e;}}function g(n){throw n+1;}f(5);", "11"),
        ("class C{#x=3;read(){return this.#x;}run(){return this.read();}}new C().run();", "3"),
        ("class C{#x=3;m(a){try{throw a;}catch(e){return ()=>this.#x+e;}}}new C().m(5)();", "8"),
        ("function f(n){return n?f(n-1):1;}let first=f;f=n=>42;first(1);", "42"),
        ("function f(x){return arguments[0]+this.k+x;}f.call({k:3},2);", "7"),
        ("function f(x){return ()=>x+this.k+arguments[0];}f.call({k:4},3)();", "10"),
        ("function f(a){'use strict';return this===undefined&&arguments[0]===a;}f(3);", "true"),
        ("function f(n){eval('var g=()=>7');return g()+n;}f(2);", "9"),
        ("function f(x){return x+1;}function g(f){return f(3);}g(x=>x*2);", "6"),
    ]);
}

#[law]
fn js_class_addresses_preserve_receivers_and_brands() {
    check_js_projections(&[
        ("class A{get m(){let x=this.n;return function(){return x+this.n;};}}class B extends A{run(){this.n=4;return super.m();}}new B().run();", "8"),
        ("class A{m(){return 1;}}class B extends A{run(){return super[(Object.setPrototypeOf(B.prototype,{m(){return 9;}}),'m')]();}}new B().run();", "9"),
        ("let n=0;class A{}class B extends A{constructor(){try{super[++n];}catch(e){}super();}}new B();n;", "0"),
        ("class A{get x(){return this.n;}set x(v){this.n=v;}}class B extends A{m(){this.n=2;let i=0;let old=super[(i++,'x')]++;super.x+=4;return old+':'+this.n+':'+i;}}new B().m();", "2:7:1"),
        ("class A{get x(){return 1;}set x(v){this.n=v;}}class B extends A{m(){let n=0;super.x||=++n;[super.x]=[8];return n+':'+this.n;}}new B().m();", "0:8"),
        ("class C{#x=1;m(a){return ()=>a+this.#x;}}let r=new C().m(5);r();", "6"),
        ("class C{#x=1;inc(v){'use strict';let x=v;this.#x+=x;return this.#x;}}new C().inc(6);", "7"),
        ("class A{#x=2;read(){return class B{read(o){return o.#x;}};}}let a=new A();let B=a.read();new B().read(a);", "2"),
        ("class A{#x=2;read(){return class B{#x=3;read(){return this.#x;}};}}let B=new A().read();new B().read();", "3"),
        ("let A=class{#x=3;read(o){return o.#x;}};let a=new A(),r;try{a.read(new Proxy(a,{}));}catch(e){r=e.name;}r;", "TypeError"),
        ("class C{static #x=3;static y=this.#x+1;static get(){return ()=>this.#x+this.y;}}C.get()();", "7"),
        ("class C{#x=2;value=this.#x;f=()=>this.value+this.#x;}new C().f();", "4"),
        ("class B{get k(){return 5;}}class C extends B{#x=3;get(){return ()=>super.k+this.#x;}}new C().get()();", "8"),
        ("class C{#v=3;get x(){return this.#v;}set x(v){this.#v=v;}}let c=new C();c.x=7;c.x;", "7"),
        ("class C{#v=3;has(o){return #v in o;}value(){return eval('this.#v');}}let c=new C();c.has(c)+':'+c.has({})+':'+c.value();", "true:false:3"),
    ]);
}

#[law]
fn js_literal_and_chain_scopes_keep_their_receivers() {
    check_js_projections(&[
        ("let log='';function v(k){log+=k;return {valueOf(){log+=k*2;return k}}}let n=v(1)+v(3)+v(5)+v(7);n+':'+log;", "16:1326510714"),
        ("(function(){var mask=15;function hash(k){return k|0;}return {get:function(k){return hash(k)&mask;}}.get(31);})();", "15"),
        ("function f(k){function g(x){return x+k;}return {get n(){return g(1);},m(k){return g(k)+this.n;}};}f(4).m(2);", "11"),
        ("let x=1e16;x-x+1;", "1"),
        ("let x=1;x+2+'3'+4+5;", "3345"),
        ("function f(x){return x+2-3+4-5+6;}f(10);", "14"),
        ("let l='';function v(x){l+=x;return x}function* g(){return v(1)+v(2)+(yield 3)+v(4)+(yield 5)+v(6);}let i=g();i.next();i.next(3);i.next(5).value+':'+l;", "21:1246"),
        ("let n=0;function bad(){throw 7;}try{n=1+2+bad()+(n=99)}catch(e){n+=e;}n;", "7"),
        ("let x=3;x+1<5===true;", "true"),
        ("let o={__proto__:{x:9},m(){return {x:super.x,y:()=>super.x};}};let r=o.m();r.x+':'+r.y();", "9:9"),
        ("let o={__proto__:{x:4},m(){return {__proto__:{x:7},get y(){return super.x;},z(){return super.x;}};}};let r=o.m();r.y+':'+r.z();", "7:7"),
        ("function f(k,x,rest){let o={[k]:()=>x,...rest};return [o[k](),, ...[o.y],x].join(':');}f('a',3,{y:5});", "3::5:3"),
        ("function f(o,k,x){return (o?.[k])(x);} f({n:4,m(x){return this.n+x;}},'m',3);", "7"),
        ("function f(o,k){let i=0;let a=o?.[k]?.(++i);return i+':'+a;}f(null,'x')+':'+f({x:n=>n+4},'x');", "0:undefined:1:5"),
        ("function f(o,k){return delete o?.[k];}let o={x:2};f(null,'x')+':'+f(o,'x')+':'+('x' in o);", "true:true:false"),
        ("let n=0,o=null;let v=(o?.a.b)?.(++n);v+':'+n+':'+delete o?.a.b;", "undefined:0:true"),
        ("let n=0,o={get a(){n++;return {v:4,m(x){return this.v+x;}};}};(o?.a.m)(3)+':'+n;", "7:1"),
        ("let o={v:false};Object.defineProperty(o,'x',{configurable:false});o?.v+':'+delete o?.x;", "false:false"),
        ("function f(o,k,x){return o?.[k?.name]?.(x);}f({a:x=>x+1},{name:'a'},3);", "4"),
        ("class C{#n=4;m(x){return this?.f?.(()=>this.#n+x);}f(g){return g();}}new C().m(2);", "6"),
    ]);
}

#[law]
fn js_local_addresses_eliminate_environment_walks() {
    check_js_projections(&[
        ("function f(){try{return typeof x;}catch(e){return e.name;}let x=3;}f();", "ReferenceError"),
        ("function f(x){try{x=1;let x;}catch(e){return e.name;}}f(2);", "ReferenceError"),
        ("function f(x){return [typeof x,delete x,x].join(':');}f(3);", "number:false:3"),
        ("function f(){let a={x:3,m(){return this.x}};with(a){return m();}}f();", "3"),
    ]);
    // Wide bundle scopes exceed the register file if each nested let
    // retains one temporary per binding or per lexical hop.
    for kind in ["var", "const"] {
        let names = (0..300).map(|i| format!("x{i}={i}")).collect::<Vec<_>>().join(",");
        let src = format!("(function(){{{kind} {names};return ()=>x0+x127+x299;}})()();");
        check_js_projections(&[(&src, "426")]);
    }
    let names = source_names(&project::JS_INTERP).unwrap();
    for src in [
        "(function(){var mask=15;function hash(k){return k|0;}return {get:function(k){return hash(k)&mask;}}.get(31);})();",
        "function f(k){function g(x){return x+k;}return {get n(){return g(1);}}.n;}f(4);",
        "function f(o){return delete o.x;}f({x:1});",
        "function f(o){'use strict';return delete o.x;}f({x:1});",
        "function F(){this.f=()=>new.target===F;}new F().f();",
        "function f(x){return ()=>this.a+x+arguments[0];}f.call({a:2},3)();",
        "function f(n){var s=1;for(var i=0;i<n;i++)s+=i;return s;}f(4);",
        "function f(k){let n=0;switch(k){case 1:let x=k+2;n=x;default:n+=k;}return n;}f(1);",
        "function sum(xs){let s=0;for(const [a,b] of xs){s+=a+b;}return s;}sum([[1,2]]);",
        "function f(xs){let s=0;for(let {x:a,y:b} of xs){s+=a+b;}return s;}f([{x:1,y:2}]);",
        "function f({a,b}){return a+b;}f({a:1,b:2});",
        "function sum(n){let s=0;let i=0;while(i<n){i=i+1;s=s+i;}return s;}sum(10);",
        "function sum(xs){let s=0;for(const x of xs){s+=x;}return s;}sum([1,2]);",
        "function count(o){let n=0;for(let k in o){n+=o[k];}return n;}count({x:1});",
        "function f(x){return [x,,x+1];}f(2);",
        "function f(x,k){return {[k]:x};}f(2,'y');",
        "function f(o,k){return o?.[k];}f({y:2},'y');",
        "function f(x){return `v=${x}`;}f(2);",
        "let f=x=>(x+1,x?x+2:x-2);f(3);",
        "let s=0;for(let i=1;i<=5;i++){s+=i;}s;",
        "function make(n){return ()=>{n=n+1;return n;};}let inc=make(5);inc();inc();",
        "try{throw 42;}catch(e){e+1;}",
        "function f(x){try{if(x<0)throw 'neg';return 'ok';}catch(e){return e;}}f(-1)+f(1);",
        "let o={};for(let i=0;i<3;i++){o[i]=i*i;}o[2]+o[1];",
        "class A{['k']=5;}new A().k;",
    ] {
        let (_, (), code) = eval_p1(&mut js_vm(), src, |_| ()).unwrap();
        let dispatch = residual_dispatch(&names, "js", &code).unwrap();
        assert_eq!(dispatch.dispatch(), 0, "{src}: {code}");
    }
}

/// Isolate the installation from calls by name. Creating the binding
/// must not retain a dynamic object-environment search in the residual.
#[law]
fn js_block_function_initialization_uses_layout() {
    let src = "(function(){'use strict';{function f(){return 7;}}return 1;})();";
    let (_, (), code) = eval_p1(&mut js_vm(), src, |_| ()).unwrap();
    assert!(!code.contains("JI-WITH"), "{code}");
}

/// A pooled JS VM, reset and leased again, answers a probe as a fresh one does after a program
/// that mutates globals and prototypes: the pool cannot leak state across tests.
#[law]
fn js_reset_vm_behaves_like_a_fresh_one() {
    const DIRTY: &str = "globalThis.leaked = 1; var declared = 2; Object.prototype.polluted = 3; Array.prototype.polluted = 4; 0;";
    const PROBE: &str = "[typeof leaked, typeof declared, typeof Object.prototype.polluted, typeof Array.prototype.polluted, [1].map(x => x + 1)[0]].join(',')";
    let want = js_direct_str(&mut fresh_js_vm(), PROBE).unwrap();
    {
        let mut used = js_vm();
        js_direct_str(&mut used, DIRTY).unwrap();
        assert_ne!(js_direct_str(&mut used, PROBE).unwrap(), want, "the dirty VM shows its mutations");
    }
    let mut reused = js_vm();
    assert_eq!(js_direct_str(&mut reused, PROBE).unwrap(), want, "a reset VM behaves like a fresh one");
}

#[law]
fn js_parameter_reads_eliminate_environment_walks() {
    let names = source_names(&project::JS_INTERP).unwrap();
    for source in [
        "let add=(x,y)=>x+y;add(3,4);",
        "let f=(x=1,y=2)=>{var x;return x+y;};f();",
    ] {
        let (_, (), code) = eval_p1(&mut js_vm(), source, |_| ()).unwrap();
        let dispatch = residual_dispatch(&names, "js", &code).unwrap();
        assert_eq!(dispatch.dispatch(), 0, "{source}: {code}");
    }
}

#[law]
fn js_arrow_and_constructor_parameter_layouts() {
    check_js_projections(&[
        ("function C(){let o={m(){return new.target},get x(){return new.target}};this.v=[o.m()===undefined,o.x===undefined,(()=>new.target)()===C].join(':')}new C().v;", "true:true:true"),
        ("class B{constructor(){this.nt=new.target}}class D extends B{constructor(){super()}}function T(){}let x=Reflect.construct(D,[],T);(x.nt===T)+':'+(new D().nt===D);", "true:true"),
        ("function C(){let f=function(){return new.target};this.v=f.call(this)===undefined;}new C().v;", "true"),
        ("function C(){}let o=new C();let r=[];for(let f of [Map,Set,ArrayBuffer,Uint8Array,Proxy]){try{f.call(o)}catch(e){r.push(e.name)}}r.join(',');", "TypeError,TypeError,TypeError,TypeError,TypeError"),
        ("let n=new Number(3);[Number.call(n,9),n.valueOf(),typeof String.call(n,4),typeof Boolean.call(n,1)].join(':');", "9:3:string:boolean"),
        ("class A extends Uint16Array{}class M extends Map{}class R extends RegExp{}[new A(2) instanceof A,new M() instanceof M,new R('x') instanceof R].join(':');", "true:true:true"),
        ("function outer(x){return ((y,z)=>{y++;return arguments[0]+':'+y+':'+z;})(2);}outer(7);", "7:3:undefined"),
        ("let pair=(x,y)=>[()=>++x,()=>y];let a=pair(1,2),b=pair(4,5);a[0]()+':'+b[0]()+':'+a[1]();", "2:5:2"),
        ("class C{constructor(x,y){x++;this.v=arguments[0]+':'+x+':'+y;}}new C(2).v;", "2:3:undefined"),
        ("class B{constructor(x){this.x=x;}}class D extends B{constructor(a,b){super(b);this.y=a;}}let d=new D(3,4);d.x+':'+d.y;", "4:3"),
        ("let f=({x},...xs)=>x+xs[0];f({x:2},3);", "5"),
    ]);
}

#[law]
fn js_parameter_closures_keep_their_own_bindings() {
    check_js_projections(&[
        ("function f(x=1,g=()=>x){var x;x++;return x+':'+g();} f();", "2:1"),
        ("function f(x=1,g=()=>x){x=3;return g();} f();", "3"),
        ("function f(x=1,g=()=>x){if(false){var x;}x=5;return g();} f();", "1"),
        ("function* f(x=1,g=()=>x){var x=3;yield g();} f().next().value;", "1"),
        ("let r;async function f(x=1,g=()=>x){var x=3;r=g();} f();r;", "1"),
        ("const f=(x=1,g=()=>x)=>{var x=3;return g();};f();", "1"),
        ("class C{constructor(x=1,g=()=>x){var x=3;this.x=g();}}new C().x;", "1"),
        ("let g;function f({[(g=()=>x,'k')]:x}){var x=4;return x+':'+g();}f({k:1});", "4:1"),
        ("function f([x=2],g=()=>x){var [x]=[4];return x+':'+g();}f([]);", "4:2"),
        ("function f(a=0,g=()=>arguments[0]){arguments=[3];return g();}f(4);", "3"),
        ("function f(a=0,g=()=>arguments[0]){var arguments=[3];return g();}f(4);", "4"),
    ]);
}

#[law]
fn js_eval_declarations_target_the_active_variable_scope() {
    check_js_projections(&[
        (r#"function f(){let x=1;let g=eval("'use strict';var x;function x(){return y;}let y=3;var x;x;");return g()+':'+x;}f();"#, "3:1"),
        (r#"function f(){eval("var x=7");let a=eval("'use strict';function x(){return 4;}x();");return a+':'+x;}f();"#, "4:7"),
        (r#"eval("'use strict';var x=1;var x;function g(){return x;}x=9;g();");"#, "9"),
        ("function f(x=1,g=()=>x){eval('var x=3');return (delete x)+':'+x+':'+g();}f();", "true:1:1"),
        ("function f(x=1,g=()=>x){eval('function x(){return 2}');return x()+':'+g();}f();", "2:1"),
        ("let x=1;function f(){eval('function x(){return 2}');return x();}f()+':'+x;", "2:1"),
        (r#"let f=(x=1,g=()=>x)=>eval("var x=3;x+':'+g()");f();"#, "3:1"),
        ("function f(a){eval('var arguments');return arguments[0];}f(7);", "7"),
        ("function f(x){eval('var x=3');return x+':'+arguments[0];}f(2);", "3:3"),
    ]);
}

#[law]
fn js_eval_parameter_phase_ends_before_body() {
    check_js_projections(&[
        ("let f=(x=eval('var a=3;1'))=>{eval('var b=4');return a+b+x};f();", "8"),
        ("'use strict';let f=(x=eval('var a=3;1'))=>{eval('var b=4');return typeof a+':'+typeof b};f();", "undefined:undefined"),
        ("let f=()=>{'use strict';eval('var a=1');return typeof a};f();", "undefined"),
        ("function f(arguments){eval('var arguments=7');return arguments;}f(2);", "7"),
        ("function f(x=eval('var arguments; 3')){return x;}f();", "3"),
        ("function f(x=eval('function x(){}')){}try{f();}catch(e){e.name;}", "SyntaxError"),
        ("function f(x=eval('switch(0){case 1:var x;}')){}try{f();}catch(e){e.name;}", "SyntaxError"),
        ("function* g(n=1){yield 1;eval('var n=3');yield n;}let a=g();a.next();a.next().value;", "3"),
        ("function* g(n=1){yield 1;eval('var arguments=3');yield arguments;}let a=g();a.next();a.next().value;", "3"),
        ("let f=(n=1)=>eval('var n=3;n');f();", "3"),
        ("function f(n=(()=>eval('var n=3;n'))()){return n;}f();", "3"),
    ]);
}

#[law]
fn js_eval_conflicts_follow_loop_and_catch_bindings() {
    check_js_projections(&[
        ("function f(){for(let i=0;i<1;i++){try{eval('var i=7');}catch(e){return e instanceof SyntaxError;}}return false;} f();", "true"),
        ("function f(){for(let i of [1]){try{eval('var i=7');}catch(e){return e instanceof SyntaxError;}}return false;} f();", "true"),
        ("function f(){for(let i in {x:1}){try{eval('var i=7');}catch(e){return e instanceof SyntaxError;}}return false;} f();", "true"),
        ("function f(){try{throw {x:3};}catch({x}){try{eval('var x');}catch(e){return e instanceof SyntaxError;}}return false;} f();", "true"),
        ("function f(){try{throw 3;}catch(x){eval('var x');return x===3;}} f();", "true"),
        ("function f(){try{for(let x of eval('var x;[1]')){}}catch(e){return e instanceof SyntaxError;}return false;} f();", "true"),
        ("function f(){try{for(let x=eval('var x;1');false;){}}catch(e){return e instanceof SyntaxError;}return false;} f();", "true"),
        ("function f({x}){eval('var x=2');return x===2;} f({x:1});", "true"),
        ("function f(){for(const {x} of [{x:1}]){try{eval('var x');}catch(e){return e instanceof SyntaxError;}}return false;} f();", "true"),
        ("function* f(){for(let i of [1]){yield i;try{eval('var i');}catch(e){yield e instanceof SyntaxError;}}}let a=f();a.next(); a.next().value;", "true"),
        ("function f(){for(let i=0;i<1;i++){let x=eval(\"'use strict';var i=9;i\");return i===0&&x===9;}return false;} f();", "true"),
        ("function f(){try{for(let i=0;i<1;eval('var i'),i++){}}catch(e){return e instanceof SyntaxError;}return false;} f();", "true"),
    ]);
}

#[law]
fn js_eval_scope_scan() {
    let mut vm = js_vm();
    for (src, expected) in [
        ("(eval)('var x');", Value::TRUE),
        ("other?.(eval('var x'));", Value::TRUE),
        ("let saved=eval; eval.call(null, ''); eval?.(''); (0,eval)('');", Value::FALSE),
    ] {
        let ast = js::source(&mut vm, src, "test.js").unwrap();
        vm.root_forever(ast);
        let name = boot::datum(&mut vm, br#""eval""#);
        assert_eq!(call(&mut vm, "js-uses-ident?", &[ast, name, Value::TRUE]).unwrap(), expected, "{src}");
    }
}

/// Only the runtime string enters PerformEval. The enclosing program
/// specializes once and supplies the activation of each call.
#[law]
fn js_eval_runtime_source_preserves_the_callers_cells() {
    let mut vm = js_vm();
    let src = "function f(source,x){eval(source);return x;} f('x+=2',3)+':'+f('x*=3',4);";
    let (v, (), code) = eval_p1(&mut vm, src, |_| ()).unwrap();
    assert_eq!(val_str(&mut vm, v), "5:12");
    assert!(code.contains("es-perform-eval"), "{code}");
    assert!(!code.contains("js-parse") && !code.contains("ji-eval-parse"), "{code}");
}

#[law]
fn js_sequence_only_forwards_tail_position_to_the_last_operand() {
    check_js_projections(&[
        ("'use strict';let s='';function add(x){s+=x;return s;}function f(){return (add('a'),add('b'),add('c'));}f();", "abc"),
        ("'use strict';let i=1;let inc=x=>x+1;let f=x=>(i+=x,inc(i));f(3)+':'+i;", "5:4"),
        ("let i=1;let y=(i++,i*=3,i+1);i+':'+y;", "6:7"),
    ]);
}

#[law]
fn js_switch_and_pattern_walks_follow_syntax() {
    let src = "function hash(k){switch(typeof k){case 'number':if((k|0)==k)return k;case 'string':return 1;default:return 0;}}hash(31);";
    let (_, (), code) = eval_p1(&mut js_vm(), src, |_| ()).unwrap();
    assert!(!code.contains("\"continue\"") && !code.contains("\"normal\""), "unexpected switch completion table: {code}");
    check_js_projections(&[
        (src, "31"),
        ("let s='';switch(3){case (s+='a',1):s+='x';default:s+='d';case (s+='b',2):s+='y';}s;", "abdy"),
        ("let i=0;while(i<4){switch(++i){case 1:try{continue;}finally{i++;}case 3:if(i===3)break;default:i+=10;}}i;", "14"),
        ("function f(x){switch(x){case 1:let x=4;case 2:return x;}}f(1);", "4"),
        ("let x=3;let r;try{switch(0){case x:break;default:let x=4;}}catch(e){r=e.name;}r;", "ReferenceError"),
        ("let x=2;let f;switch(x){case 2:f=()=>x;default:const [x]=[8];}f()+':'+x;", "8:2"),
        ("switch(1){case 1:1;{2;break;}}", "2"),
        ("switch(1){case 1:1;{}case 2:let x=4;break;}", "1"),
        ("switch(1){case 1:1;if(true)break;}", "undefined"),
        ("switch(1){case 1:1;let t=(()=>{9;})();break;}", "1"),
        ("switch(1){case 1:1;case 2:let t=(()=>{9;})();break;}", "1"),
        ("let r=0;for(let i=0;i<3;i++){switch(i){case 1:continue;default:r+=i;}r+=3;}r;", "8"),
        ("function f(x){let n=0; switch(x){case ++n:n+=3;break;default:n+=5;case ++n:n+=7;}return n;} f(1)+':'+f(2)+':'+f(3);", "4:9:14"),
        ("function f(xs){let [{a=2,...o},,b,...tail]=xs;return a+o.c+b+tail[0];} f([{c:4},0,6,8]);", "20"),
    ]);
}

#[law]
fn js_eval_intrinsic_identity() {
    check_js_projections(&[
        ("let load=eval;load('var salt=3;function read(){return salt}');let a=read;load('var salt=7;function read(){return salt+1}');a()+':'+read();", "7:8"),
        ("let load=eval;load('var a=1,b=2;var a;function g(){return a+b}');g()+':'+delete globalThis.a+':'+delete globalThis.g;", "3:true:true"),
        ("let locked=1,load=eval;try{load('var untouched=2;function locked(){}')}catch(e){e.name+':'+('untouched' in globalThis)}", "SyntaxError:false"),
        ("let load=eval;load('var {x}={x:7};{let x=9;function f(){return x}}');x+':'+f();", "7:9"),
        ("let other=$262.createRealm();other.global.tag=8;function f(eval){let tag=7;return eval('tag');} f(other.global.eval);", "8"),
        ("let other=$262.createRealm(); let saved=other.global.eval; other.evalScript('0'); saved===other.global.eval;", "true"),
        ("globalThis.eval = s => 'custom:' + s; eval('1+2');", "custom:1+2"),
        ("let saved=eval; globalThis.eval=()=>0; function f(eval){let x=7;return eval('x');} f(saved);", "7"),
        ("function f(){let x=9;return eval((globalThis.eval=()=>0,'x'));} f();", "9"),
        ("let n=0, saved=eval; Object.defineProperty(globalThis,'eval',{get(){n++;return saved;}}); function f(){let x=5;return eval('x');} f()+':'+n;", "5:1"),
        ("function f(){let hidden=8;return eval?.('typeof hidden')+':'+(0,eval)('typeof hidden');} f();", "undefined:undefined"),
    ]);
}

#[law]
fn js_resolved_binding_write_rules() {
    check_js_projections(&[
        ("const x=1;function f(x){x++;return x+':'+arguments[0];} f(2)+':'+x;", "3:3:1"),
        ("let x=1, result; {const x=2; try{x++;}catch(e){result=e.name;}} x+=4; result+':'+x;", "TypeError:5"),
        ("let f=function self(){self=1;return self;}; f()===f;", "true"),
        ("let f=function self(){'use strict';self=1;}; try{f();}catch(e){e.name;}", "TypeError"),
        ("class C{static write(){C=1;}} let result;try{C.write();}catch(e){result=e.name;} C=2;result+':'+C;", "TypeError:2"),
        ("let o={},f;Object.defineProperty(o,'x',{value:1});with(o){f=function(){'use strict';x=2;};}try{f();}catch(e){e.name;}", "TypeError"),
        ("let o={x:1},f;with(o){f=function(){'use strict';x+=2;return x;};} f()+':'+o.x;", "3:3"),
    ]);
}

#[law]
fn js_object_environment_lookup() {
    check_js_projections(&[
        ("Object.prototype.inherited=12;let a;with({inherited:7,[Symbol.unscopables]:{inherited:true}}){a=typeof inherited+':'+inherited;}a==='number:12';", "true"),
        ("let n=0;Object.defineProperty(Object.prototype,'prop',{get(){n++;return 9;},configurable:true});let t=typeof prop;t==='number'&&n===1;", "true"),
        ("let n=0;let obj={x:2,get [Symbol.unscopables](){return {x:++n===1}}}; let x=1,r;with(obj){r=x+':'+x;}r==='1:2'&&n===2;", "true"),
        ("let r;with({}){r=typeof neverDeclared;}r==='undefined';", "true"),
        ("let obj={x:1}; let r; with(obj){r=delete x;}r&&!('x' in obj);", "true"),
        ("let r;try{with(null){r=1;}}catch(e){r=e instanceof TypeError;}r===true;", "true"),
        ("let r;with('abc'){r=length;}r===3;", "true"),
        ("let r=false;Object.defineProperty(Object.prototype,'bad',{get(){throw 17;},configurable:true});try{with({[Symbol.unscopables]:{bad:true}}){typeof bad;}}catch(e){r=e===17;}r;", "true"),
        ("let r=false;try{with({}){typeof later;}}catch(e){r=e instanceof ReferenceError;} let later;r;", "true"),
        ("let r;with({f(){return this;},[Symbol.unscopables]:{f:true}}){r=f();}function f(){'use strict';return this;}r===undefined;", "true"),
    ]);
}

#[law]
fn js_with_scope_order() {
    check_js_projections(&[
        ("let x=1,r,n=0;with({x:7,get [Symbol.unscopables](){return {x:++n===1};}}){r=x+':'+x;}r;", "1:7"),
        ("let o={x:4,f(){return this.x;}},g;with(o){g=()=>f();}o.x=8;g();", "8"),
        ("let x=2,g,o={x:4};with(o){g=()=>x;}let a=g();delete o.x;a+':'+g();", "4:2"),
        // Both HasBinding and GetBindingValue call HasProperty on a with object.
        ("let n=0,r;with(new Proxy({x:4},{has(t,k){if(k==='x')n++;return k in t;}})){r=x;}n;", "2"),
        ("let x=1,n=0;with(new Proxy({},{has(o,k){if(k==='x')n++;return false;}})){x++;} x+':'+n;", "2:1"),
        ("let x=2,o={};with(o){x+=(o.x=5);} x+':'+o.x;", "7:5"),
        ("let r; with({'%js-evars':true,x:4,f(){return this.x;}}){r=f();} r;", "4"),
        ("function f(undefined){return typeof undefined+':'+undefined;} f(7);", "number:7"),
        ("let o={x:1},r; with(o){let x=2; with({}){x+=3;} r=x;} r+':'+o.x;", "5:1"),
        ("let r; with({f(){return 1}}){let f=()=>2; with({}){r=f();}} r;", "2"),
        ("let r; with({x:1}){let x=2; with({x:3,[Symbol.unscopables]:{x:true}}){r=()=>x;}} r();", "2"),
        ("let r; with({x:1}){with({x:4,f(){return this.x;}}){r=f();}} r;", "4"),
        ("function f(){with({}){eval('var x=7');}return x;} f()+':'+typeof x;", "7:undefined"),
    ]);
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

/// An identifier reference keeps its use site's strictness. Resolving an
/// unbound name precedes RHS evaluation, while PutValue follows it.
#[law]
fn js_global_write_references() {
    check_js_projections(&[
        ("'use strict'; Object.prototype.inheritedGlobal=3; inheritedGlobal+=2; globalThis.inheritedGlobal===5&&Object.prototype.inheritedGlobal===3;", "true"),
        ("'use strict';let n=0;Object.defineProperty(Object.prototype,'myProp',{get(){n++;return 3;},set(v){n+=v},configurable:true});myProp++;n;", "5"),
        ("'use strict';let r=false;try{missingName=(globalThis.missingName=1)}catch(e){r=e instanceof ReferenceError}r&&missingName===1;", "true"),
        ("'use strict';globalThis.a=1;let r=false;try{a=(delete globalThis.a,2)}catch(e){r=e instanceof ReferenceError}r&&!('a' in globalThis);", "true"),
        ("'use strict';let r;try{({a:undeclared}={get a(){globalThis.undeclared=3;return 5;}})}catch(e){r=e instanceof ReferenceError}r&&undeclared===3;", "true"),
        ("function f(){'use strict';return function g(){g=1;}}let ok=false;try{f()()}catch(e){ok=e instanceof TypeError}ok;", "true"),
        ("let r=false,o={x:1};with(o){let f=function(){'use strict';x=(delete o.x,4)};try{f()}catch(e){r=e instanceof ReferenceError}}r&&!('x' in o);", "true"),
    ]);
}

/// Simple targets resolve before the corresponding source read. Nested
/// patterns begin resolving their children once they receive the value.
#[law]
fn js_destructuring_reference_order() {
    check_js_projections(&[
        ("let n=0,it={[Symbol.iterator](){return this},next(){return {get value(){n++;return 7}}}};let [,x]=it;[,x]=it;n+':'+x;", "2:7"),
        ("let n=0,it={[Symbol.iterator](){return this},next(){return {get value(){throw 1}}},return(){n++;return {}}};let [,]=it;[,]=it;n;", "2"),
        ("let log=[],o={};function k(){log.push(1);return 'x'}({a:o[k()]=5}={get a(){log.push(2)}});log.join('')+':'+o.x;", "12:5"),
        ("let x=0,o={x:1};with(o){({a:x}={get a(){delete o.x;return 5;}})}x===0&&o.x===5;", "true"),
        ("let x=0,o={x:1};with(o){[x]={[Symbol.iterator](){return this},next(){delete o.x;return {value:4}}}}x===0&&o.x===4;", "true"),
        ("let x=0,o={x:1};with(o){[...x]={[Symbol.iterator](){return this},next(){delete o.x;return {done:true}}}}x===0&&o.x.length===0;", "true"),
        ("let x=0,o={x:1};with(o){({...x}={get a(){delete o.x;return 4;}})}x===0&&o.x.a===4;", "true"),
        ("let a,b,c,r;[a,,b=4,...r]=[2,3,undefined,8,9];({k:c=5}={});[a,b,c,...r].join(',');", "2,4,5,8,9"),
        ("let obj={},log=[];function key(){log.push(1);return 'x'}[obj[key()]=5]={[Symbol.iterator](){return this},next(){log.push(2);return {done:true}}};[...log,obj.x].join(',');", "1,2,5"),
        ("let a,b;({a=()=>0,x:[b]}={x:[2]});a.name==='a'&&b===2;", "true"),
        ("let x=0,log=[];function key(){throw 4}try{[x[key()]]={[Symbol.iterator](){return this},next(){log.push(2);return {value:2}},return(){log.push(3);return {}}}}catch(e){log.push(e)}log.join(',');", "3,4"),
        ("var {a,b=2}={a:1};var [c,d]=[3,4];a+b+c+d;", "10"),
        ("let x=0;for([x] of [[1],[2]]){}x;", "2"),
        ("let x=0;let r=([x]=[1]);r[0]===1&&x===1;", "true"),
    ]);
}

/// Abrupt resumes must unwind inside-out, even across another suspension.
#[law]
fn js_generator_completions() {
    check_js_projections(&[
        // Resource lifetime spans yields and ends before the iterator or enclosing block closes.
        ("let n=0;function* g(){for(using x of [{[Symbol.dispose](){n++;}},{[Symbol.dispose](){n++;}}])yield n;}let it=g();[it.next().value,it.next().value,it.return(5).value,n].join(':');", "0:1:5:2"),
        ("let log='';function r(c){return {[Symbol.dispose](){log+=c}}}function* g(){using a=r('a');for(using b of [r('b')]){using c=r('c');yield 4;}yield log;}let i=g();i.next();let v=i.next().value;i.next();v+':'+log;", "cb:cba"),
        ("let log='';function* items(){try{yield {[Symbol.dispose](){log+='d';}};}finally{log+='i';}}function* g(){try{for(using v of items()){try{yield 1;}finally{log+='f';yield 2;}}}finally{log+='g';}}let i=g();i.next();let r=i.return(3);let a=log;let b=i.next();r.value+':'+a+':'+b.value+':'+log;", "2:f:3:fdig"),
        ("let log='';function* items(){try{yield {[Symbol.dispose](){log+='d';throw 'err';}};}finally{log+='i';}}function* g(){for(using v of items())yield 1;}let i=g();i.next();let a;try{i.return(7)}catch(e){a=e;}a+':'+log+':'+i.next().done;", "err:di:true"),
        ("let log='';function* items(){try{yield {[Symbol.dispose](){log+='d';throw 'err';}};}finally{log+='i';}}function* g(){for(using v of items())yield 1;}let i=g();i.next();let a;try{i.throw('bad')}catch(e){a=e.error+':'+e.suppressed;}a+':'+log;", "err:bad:di"),
        ("let n=0;function* g(){for(let x of [1,2]){using a={[Symbol.dispose](){n+=x;}};yield n;}}let i=g();[i.next().value,i.next().value,i.next().done,n].join(':');", "0:1:true:3"),
        ("let n=0;function* g(){for(using x of [null,{[Symbol.dispose](){n++;}}])yield n;}let i=g();i.next();i.next();try{i.throw(5)}catch(e){n+=e}n;", "6"),
        ("let log='';function r(c){return {[Symbol.dispose](){log+=c}}}function* g(){for(using a of [r('a')]){for(using b of [r('b')])yield 1;}}let i=g();i.next();i.return();log;", "ba"),
        ("let n=0;function* g(){for(using v of [{[Symbol.dispose](){n++;throw 7;}}])yield 1;}let it=g();it.next();try{it.next()}catch(e){n+=e;}n+':'+it.next().done;", "8:true"),
        ("let log='';function r(c){return {[Symbol.dispose](){log+=c}}}function* g(){try{using x=r('a');yield 1;throw 'x';}catch(e){using y=r('b');yield log;}finally{using z=r('c');yield log;}}let i=g();i.next();let a=i.next().value,b=i.next().value;i.next();a+':'+b+':'+log;", "a:ab:abc"),
        ("let n=0;function* g(){let i=0;while(i<2){using x={[Symbol.dispose](){n++;}};i++;yield n;}}let i=g();[i.next().value,i.next().value,i.next().done,n].join(':');", "0:1:true:2"),
        ("let n=0;function* g(){try{using a={[Symbol.dispose](){n++;throw 8;}};yield 1;}catch(e){yield e;}finally{n+=10;}}let i=g();i.next();let a=i.next().value;i.next();a+':'+n;", "8:11"),
        ("let log='';function r(c){return {[Symbol.dispose](){log+=c}}}function* g(){try{using x=r('a');yield 1;}finally{using y=r('b');yield log;}}let i=g();i.next();let v=i.return(7).value;let r0=i.next().value;v+':'+r0+':'+log;", "a:7:ab"),
        ("function* g(){try{yield 1;}catch(e){yield e;}finally{yield 3;}} let it=g();it.next();it.throw(2).value===2&&it.next().value===3;", "true"),
        ("function* g(){try{yield 1;}finally{yield 3;}} let it=g();it.next(); let n=0;try{n=it.throw(2).value;it.next()}catch(e){n+=e}n;", "5"),
        ("let log=[];function* g(){try{for(const x of {[Symbol.iterator](){return this}, next(){return {value:1,done:false}}, return(){throw 7}}){yield x;}}finally{log.push(3)}}let it=g(); it.next(); try{it.return()}catch(e){log.push(e)}log.join(',');", "3,7"),
        ("let log=[];function* g(){try{for(const x of {[Symbol.iterator](){return this}, next(){return {value:1,done:false}}, return(){throw 7}}){yield x;}}finally{log.push(3)}}let it=g(); it.next(); try{it.throw(8)}catch(e){log.push(e)}log.join(',');", "3,8"),
        ("function* g(){try{for(let x of [1]){try{yield x;}finally{yield 2;}}}finally{yield 3;}}let it=g();it.next();[it.return(4).value,it.next().value,it.next().value].join(',');", "2,3,4"),
        ("function* g(){try{yield* [1,2];}finally{yield 3;}}let it=g();it.next();it.return(4).value===3&&it.next().value===4;", "true"),
        ("function* g(){try{for(let x of [1,2]){try{yield x;}catch(e){yield e;}}}finally{yield 3;}}let it=g();it.next();[it.throw(4).value,it.next().value,it.next().value].join(',');", "4,2,3"),
        ("function* g(){try{for(let i of [1,2]){return yield i;}}finally{yield 3;}}let it=g();[it.next().value,it.next(4).value,it.next().value].join(',');", "1,3,4"),
        ("function* g(){try{yield 1;}finally{return 7;}}let it=g();it.next();it.throw(4).value;", "7"),
        ("function* g(){try{yield 1;}finally{yield 2;}}let it=g();it.next();it.return(3);it.return(4).value===4&&it.next().done;", "true"),
        ("function* g(){try{return yield* [1];}finally{yield 2;}}let it=g();it.next();it.next().value===2&&it.next().done;", "true"),
        ("function* g(){try{yield 1;throw 2;}finally{yield 3;}}let it=g();it.next();let n=it.next().value;try{it.next()}catch(e){n+=e}n;", "5"),
        ("function* g(){for(let x of [1,2]){for(let y of [3,4]){yield x+y;} yield x;}}[...g()].join(',');", "4,5,1,5,6,2"),
        ("function* g(){for(let x of [1,2]){try{for(let y of [3,4]){try{yield x+y;}finally{yield y;}}}finally{yield x;}}}let it=g();[it.next().value,it.return(9).value,it.next().value,it.next().value].join(',');", "4,3,1,9"),
        ("function* g(){for(let x of [2,3]){while(x>0){yield x--;}}}[...g()].join(',');", "2,1,3,2,1"),
        ("function* g(){for(let x of [1,2]){let y=1+(yield x);yield y;}}let it=g();[it.next().value,it.next(9).value,it.next().value].join(',');", "1,10,2"),
    ]);
}

/// Suspended declarations must initialize the cells captured at scope entry.
#[law]
fn js_generator_scopes() {
    check_js_projections(&[
        // One request fills one buffer. A finite bound makes an eager regression observable.
        ("let writes=0;function* files(){let n=0;while(n<3){let b=new Uint8Array(4);for(let i=0;i<b.length;i++){b[i]=i+n;writes++}n++;yield b}}let g=files(),v=g.next().value;g.return();writes+':'+v[3];", "4:3"),
        ("let inner;function* g(){yield (inner=function*(){if(true)yield 2;},yield 1);yield* inner();}let i=g();[i.next().value,i.next(3).value,i.next().value].join(':');", "1:3:2"),
        ("function* g(){try{return [yield 1,(()=>{throw 7})()];}catch(e){return [e,yield 2];}}let i=g();i.next();let v=i.next(8).value;v+':'+i.next(9).value.join(':');", "2:7:9"),
        ("function* g(x){try{throw x;}catch(e){yield x+e;}finally{yield x;}}[...g(3)].join(':');", "6:3"),
        ("function* g(x){try{throw x;}catch(e){yield x+e;}}[...g(3)].join(':');", "6"),
        ("function* g(x){let k=()=>x;let y=(yield 1)+x;return k()+y;}let a=g(3);a.next();a.next(2).value;", "8"),
        ("function* g(x){for(let [n=yield x] of [[]])yield n+x;}let a=g(2);a.next();a.next(4).value;", "6"),
        ("function* g(x){let y=x;yield y;yield (()=>y)();}let i=g(5);i.next();i.next().value;", "5"),
        ("function* g(x){let y=()=>x;return [y(),(yield 1),()=>x];}let i=g(3);i.next();let a=i.next(7).value;a[0]+a[1]+a[2]();", "13"),
        ("let n=0;function* g(){return [++n,yield 4,n];}let i=g();i.next();i.next(8).value.join(':');", "1:8:1"),
        ("let a=[2];function* g(){return [...a,,yield 1];}let it=g();it.next();a[0]=7;let b=it.next(3).value;b.join(':')+':'+(1 in b);", "2::3:false"),
        ("function* g(x){let y=x;yield y;y++;yield y;}[...g(2)].join(':');", "2:3"),
        ("function* g(x){yield x+(yield 1);}let i=g(5);i.next();i.next(4).value;", "9"),
        ("function* g(x){try{yield x;}finally{yield x+1;}}[...g(2)].join(':');", "2:3"),
        ("let n=0;function* g(){yield (n++,yield ++n);}let i=g();[i.next().value,i.next(7).value,i.next().done,n].join(',');", "2,7,true,2"),
        ("let n=0;function* g(){let a=++n,b=yield a,c=++n;return [a,b,c,n].join(',');}let i=g();i.next();i.next(7).value;", "1,7,2,2"),
        ("let n=0;function* g(){return ++n+(yield ++n)+(yield ++n);}let i=g();[i.next().value,i.next(5).value,i.next(7).value,n].join(',');", "2,3,13,3"),
        ("let n=0;function* g(){let x=++n+(yield ++n);return x+n;}let i=g();i.next();i.next(5).value;", "8"),
        ("let n=0;function* g(){return (n++===0)?(yield 1):42;}let i=g();i.next();i.next(5).value+':'+n;", "5:1"),
        ("function* g(){class A { static x=1; } yield A.x; class B extends A { static x=2; } yield B.x;} [...g()].join(',');", "1,2"),
        ("function* g(){class A { [yield 1](){return 7;} } return new A().m();} let i=g(); i.next().value+':'+i.next('m').value;", "1:7"),
        ("function* g(a){let owner=arguments;yield a;arguments={};a+=1;yield owner[0];}let p=g(2),q=g(8);p.next();q.next();p.next().value+':'+q.next().value;", "3:9"),
        ("function* g(a,a){yield a;a=7;yield arguments[0]+':'+arguments[1];}let p=g(3),q=g(3,4);p.next();q.next();p.next().value+':'+q.next().value;", "3:undefined:3:7"),
        ("function* g(a=1){a=7;yield arguments[0];}g(3).next().value;", "3"),
        ("let n=0;function* g(a=eval('++n')){yield a;}let p=g();n+':'+p.next().value;", "1:1"),
        ("let n=0;function* g(){using x=yield 1;yield n;}let it=g();it.next();let v=it.next({[Symbol.dispose](){n++;}}).value;it.next();it.next();v+':'+n;", "0:1"),
        ("function* g(){let x=7;try{let [x=yield 2,y=x+1]=[];yield x+y;}finally{yield x;}}let it=g();it.next();it.next(4).value+':'+it.next().value;", "9:7"),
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
fn js_private_scope_precedes_class_initialization() {
    check_js_projections(&[
        ("class C{accessor x=3; #__acc_0=4; read(){return this.x+this.#__acc_0;}} new C().read();", "7"),
        ("class C{static check(){return eval('#x in this');} #x;} C.check();", "false"),
        ("class A{ #x=1; test(){let a=this;class B{static found=#x in a; #x;} return B.found;} } new A().test();", "false"),
        ("class A{static found=#x in this;static #x=1;static has(){return #x in this;}} A.found+':'+A.has();", "false:true"),
        ("function make(){return class{#x;has(o){return #x in o;}}} let A=make(),B=make();new A().has(new B());", "false"),
    ]);
}

#[law]
fn js_private_names_distinct_from_public_hash_keys() {
    check_js_projections(&[
        ("class C{ '#x'=2; #x=3; read(o){o.#x++;return o?.#x;} } let c=new C(); c.read(c)+':'+c['#x'];", "4:2"),
        ("class C{ static '#x'=5; static #x=7; static read(){this.#x=9;return this.#x;} } C.read()+':'+C['#x'];", "9:5"),
        ("class C{ '#m'(){return 1;} #m(){return 2;} run(){return this.#m()+this['#m']();} } new C().run();", "3"),
    ]);
}

#[law]
fn js_runtime_property_keys() {
    check_js_projections(&[
        ("let a=new Array(4),p=Object.create(Array.prototype);Object.defineProperty(p,'2',{get(){return this.length+3}});Object.setPrototypeOf(a,p);a[1]=false;a[3]=0;[a[1],a[2],a[3],a[0]===undefined,new Proxy(a,{get(o,k){return 'p'+k}})[2]].join(',');", "false,7,0,true,p2"),
        ("let n=0,k={toString(){n++;return '0'}};let a=new Uint8Array([51]);a[k]+':'+n;", "51:1"),
        // Both kinds of view share bytes across offsets and ownership changes.
        ("let b=new ArrayBuffer(16),a=new Uint8Array(b,4,8),d=new DataView(b,3);a[0]=42;d.setUint8(2,9);a[0]+':'+a[1]+':'+d.getUint8(1);", "42:9:42"),
        ("let b=new ArrayBuffer(5000),a=new Uint8Array(b),d=new DataView(b);a[4999]=77;let x=d.getUint8(4999);d.setUint8(4096,8);x+':'+a[4096]+':'+new Uint8Array(b)[4999];", "77:8:77"),
        ("let a=new Float64Array(600),d=new DataView(a.buffer);a[599]=3.25;let x=d.getFloat64(4792,true);d.setFloat64(0,-2.5,true);x+':'+a[0];", "3.25:-2.5"),
        ("let o=Object.freeze({k:2});delete o.k;", "false"),
        ("'use strict';let o=Object.freeze({k:2}),n=0;try{delete o?.[(++n,'k')]}catch(e){e.name+':'+n;}", "TypeError:1"),
        ("let n=0,o=null;delete o?.[++n];n;", "0"),
        ("let p=Object.freeze({x:1}),o={__proto__:p,f(){super.x=3;return this.x}};o.f();", "1"),
        ("class B{}class C extends B{f(){super.x=3}}Object.freeze(B.prototype);Object.defineProperty(C.prototype,'x',{value:1});let o=Object.freeze(new C());try{o.f()}catch(e){e.name;}", "TypeError"),
        ("let o=Object.freeze({k:2});o.k=3;o.k++;", "2"),
        ("'use strict';let o=Object.freeze({k:2}),r;try{o.k++;}catch(e){r=e.name;}r;", "TypeError"),
        ("let n=0,s=Symbol(),k={[Symbol.toPrimitive](){n++;return s;}};class C{[k]=3;}new C()[s]+':'+n;", "3:1"),
        ("let o={[null]:1,[undefined]:2,[true]:3,[-0]:4};o.null+o.undefined+o.true+o[0];", "10"),
        ("let n=0,o=null; o?.[++n]; o?.[++n](); n;", "0"),
        ("let n=0,o={v:3,m(){return this.v;}}; o[(++n,'m')]()+':'+o.m()+':'+n;", "3:3:1"),
        ("let n=0;class C{[++n](){return 4;} #x=3;read(){return this.#x;}} let c=new C();c[1]()+':'+c.read()+':'+n;", "4:3:1"),
        ("let s=Symbol('k'), t=Symbol('k'); let {[s]:a,...r}={[s]:1,[t]:2}; a+':'+(s in r)+':'+r[t];", "1:false:2"),
        ("let i=0, x, r; ({[++i]:x,...r}={1:4,2:7}); i+':'+x+':'+(1 in r)+':'+r[2];", "1:4:false:7"),
        ("function f(k,{[k]:v,...r}){return v+':'+Object.keys(r).join(',');} f('a',{a:1,b:2});", "1:b"),
        ("let n=0; const o={set x(v){n++;}, ...{x:3}}; n+':'+o.x;", "0:3"),
        ("let o={...{['__proto__']:4}}; Object.hasOwn(o,'__proto__')+':'+o.__proto__;", "true:4"),
    ]);
}

#[law]
fn js_arguments_callee_follows_parameter_layout() {
    check_js_projections(&[
        ("function f(a=1){try{arguments.callee;}catch(e){return e instanceof TypeError;}return false;} f();", "true"),
        ("function f(...a){return Object.getOwnPropertyDescriptor(arguments,'callee').get===Object.getOwnPropertyDescriptor(Function.prototype,'caller').get;} f();", "true"),
        ("function* f(a){yield arguments.callee===f;} f().next().value;", "true"),
        ("let x;async function f(){x=arguments.callee===f;} f(); x;", "true"),
        ("let r=false;try{(()=>{}).caller;}catch(e){r=e instanceof TypeError;} r;", "true"),
        ("'use strict';let r=false;try{(async()=>{}).caller;}catch(e){r=e instanceof TypeError;} r;", "true"),
        (r#"let r=$262.createRealm();let p=Object.getOwnPropertyDescriptor(Function.prototype,'caller').get;p!==r.evalScript("Object.getOwnPropertyDescriptor(Function.prototype,'caller').get");"#, "true"),
    ]);
}

#[law]
fn js_annex_b_targets_belong_to_their_parse() {
    check_js_projections(&[
        ("function g({x}){{function x(){}}return x;}g({x:7});", "7"),
        ("let g=(x=7)=>{eval('var y=2');{function x(){} function z(){return y}}return x+z()};g();", "9"),
        ("function* g(x){{function x(){} function y(){return 3}}yield x+y();}g(4).next().value;", "7"),
        ("function g(){if(true)function f(){return f;}return f()===f;}g();", "true"),
        ("function g(){let v;{v=f;function f(){}}return v===f;}g();", "true"),
        // The two block functions start at identical source offsets.
        (r#"               {function g(){return 1;}} eval("'use strict';  {function g(){return 2;}}");g();"#, "1"),
        ("function g(){switch(1){case 1:{function f(){}}break;case 2:let f;}return typeof f;} g();", "undefined"),
        ("function g(){switch(1){case 1:{function f(){}}break;case 2:function f(){}}return typeof f;} g();", "function"),
    ]);
}

#[law]
fn js_caller_tracks_innermost_activation() {
    check_js_projections(&[
        ("function probe(){return probe.caller;}function tail(n){'use strict';return n?tail(n-1):probe();}function outer(){let blocked=false;try{tail(3);}catch(e){blocked=e instanceof TypeError;}return blocked&&probe()===outer;}outer();", "true"),
        ("function probe(){return probe.caller;}function tail(){'use strict';return Math.abs(-3);}function outer(){return tail()===3&&probe()===outer;}outer();", "true"),
        ("function f(n){if(!n)return f.caller===f;let ok=f(0);return ok&&f.caller===g;} function g(){return f(1);} g()&&f.caller===null;", "true"),
        ("function f(){throw 1;} function g(){try{f();}catch(e){}return f.caller===null&&g.caller===h;} function h(){return g();} h();", "true"),
        ("function f(){return f.caller;} function g(){'use strict';return f();} let r=false;try{g();}catch(e){r=e instanceof TypeError;} r&&f.caller===null;", "true"),
        ("function f(){return h();} function h(){return f['caller']===g;} function g(){return f();} g();", "true"),
    ]);
}

#[law]
fn js_arguments_materialize_only_when_observable() {
    let mut vm = js_vm();
    let src = "function f(x){return x+1;} f(4);";
    let (v, (), code) = eval_p1(&mut vm, src, |_| ()).unwrap();
    assert_eq!(val_str(&mut vm, v), "5");
    assert!(!code.contains("\"Arguments\"") && !code.contains("\"callee\""), "{code}");
    check_js_projections(&[
        ("function f(x=arguments[1]){return x;} f(undefined,7);", "7"),
        ("function f(x){return ()=>arguments[0];} f(9)();", "9"),
        ("function f(x){x++;return eval('arguments[0]');} f(5);", "6"),
        ("function* f(){yield ()=>arguments.length;} f(1,2).next().value();", "2"),
        ("class C{constructor(x=arguments[1]){this.x=x;}} new C(undefined,3).x;", "3"),
    ]);
}

/// A mapped argument follows its own data descriptor, including writes
/// from builtins, until deletion, conversion to an accessor, or loss of writability.
#[law]
fn js_mapped_arguments_descriptor_lifetime() {
    check_js_projections(&[
        ("function f(x){Reflect.set(arguments,'0',7);return x}f(1);", "7"),
        ("function f(x){Array.prototype.fill.call(arguments,7);return x}f(1);", "7"),
        ("function f(x){Object.defineProperty(arguments,'0',{value:7});return x}f(1);", "7"),
        ("function f(x){let n=0,k={toString(){n++;return '0'}};arguments[k]=7;return n+':'+x}f(1);", "1:7"),
        ("function f(x){arguments['%js-amap']=123;x=4;return arguments[0]+':'+arguments['%js-amap']}f(1);", "4:123"),
        ("function f(x){Object.freeze(arguments);arguments[0]=6;return x}f(1);", "1"),
        ("function f(x){let a=arguments;let g=()=>x;return [a,g]}let [a,g]=f(2);Reflect.set(a,0,5);g();", "5"),
        ("function f(x){let b={};Reflect.set(arguments,0,8,b);return x+':'+b[0]}f(1);", "1:8"),
        ("function f(x){Object.defineProperty(arguments,'0',{value:7,writable:false});let n=x;x=8;return n+':'+arguments[0]}f(1);", "7:7"),
        ("function f(x){let a=arguments;Object.seal(a);Reflect.set(a,'0',3);let y=x;x=4;return y+':'+a[0]}f(1);", "3:4"),
        ("function f(x){let a=arguments;Object.defineProperty(a,0,{get(){return 5}});Object.defineProperty(a,0,{value:6,writable:true});x=9;return a[0]}f(1);", "6"),
        ("function f(x){let a=arguments;Object.defineProperty(a,0,{writable:false});a[0]=6;return x+':'+a[0]}f(1);", "1:1"),
        ("function f(x){let a=arguments;Object.defineProperty(a,0,{enumerable:false});x=6;return a[0]}f(1);", "6"),
        ("function f(x){let a=arguments,b={};Object.defineProperty(b,0,Object.getOwnPropertyDescriptor(a,0));b[0]=4;return x}f(1);", "1"),
        ("function f(x,x){Reflect.set(arguments,0,9);return x+':'+arguments[0]}f(1);", "undefined:9"),
        ("function f(x){let a=arguments;Reflect.set({},0,6,a);return x}f(1);", "6"),
        ("function f(x){arguments[0]=7;return x}f();", "undefined"),
    ]);
}

/// Hoisted functions reuse mapped parameters unless parameter expressions
/// have already split the body from the parameter environment.
#[law]
fn js_hoisted_binding_identity() {
    check_js_projections(&[
        ("function f(arguments,arguments){var arguments;return arguments;}f(1,2);", "2"),
        ("function f({x}={x:3},g=()=>x){var x=7;return x+':'+g();}f();", "7:3"),
        ("class C{static{var n=4;this.f=()=>n;}constructor(a){var b=a+2;this.g=()=>b;}}C.f()+new C(3).g();", "9"),
        ("function* g(a,h=()=>a){var a=4;yield h();yield a;}let i=g(2);i.next().value+':'+i.next().value;", "2:4"),
        ("function f(a){let read=()=>[a,b,c,d].join(':');if(false){var {x:[a,b],...c}=null;}try{var [,d]=[1,4];}finally{var b=2;}return read();}f(7);", "7:2::4"),
        ("function f(){'use strict';return eval('var a=2;let get=()=>a;var [a]=[9];get()');}f();", "9"),
        ("function f(){let r=()=>x;switch(0){case 1:var x=2;}for(var {x} of [{x:8}]){}return r();}f();", "8"),
        ("function f(a){function a(){return 2}return typeof a+':'+(arguments[0]===a)}f(1);", "function:true"),
        ("function f(a=1){function a(){return 2}return typeof a+':'+(arguments[0]===a)}f();", "function:false"),
        ("function f(a){function a(){return 2}a=9;return arguments[0]}f(1);", "9"),
        ("function f(a){function a(){return 2}arguments[0]=9;return a}f(1);", "9"),
        ("function f(a){eval('function a(){return 3}');return arguments[0]===a&&a()===3}f(1);", "true"),
        ("function* f(a){function a(){return 2}yield a===arguments[0]}f(1).next().value;", "true"),
        ("function f(a=1,g=()=>a){function a(){return 2}return g()+':'+a()}f();", "1:2"),
        ("function f(a){function a(){return 1}var a;function a(){return 2}return arguments[0]()===2}f(9);", "true"),
        ("function f(a){let b=2;function a(){return b};return arguments[0]()}f(9);", "2"),
        ("function f(a,g=()=>a){function a(){return 2}return g()+':'+a()}f(4);", "4:2"),
        ("function f(a){let x=arguments;function a(){return 3}return x[0]()}f(1);", "3"),
        ("function f(a,a){function a(){return 3}return arguments[0]+arguments[1]()}f(1,2);", "4"),
    ]);
}

#[law]
fn js_lexical_layout_initialization() {
    check_js_projections(&[
        ("function f(a){let [x,{y}]=[1,{y:2}];var z=4;function g(){return x+y+z+a}return g()}f(3);", "10"),
        ("function f(a){let g=()=>a;{let x=a,y=()=>x;x++;a=y();}return g()}f(3);", "4"),
        ("function f(a){let x; { function a(){return 1;} x=a(); } return a+':'+x}f(3);", "3:1"),
        ("function f(){let g=()=>x;let y=2,x=y+1;return g()}f();", "3"),
        ("function f(){let z=1;{let a=z,b=a+1;class C{static get(){return b}}return C.get()}}f();", "2"),
        ("function f(){for(let a=1,[b,c]=[a,2];a<2;a++){return a+b+c}}f();", "4"),
        ("function f(){var v=5;let a=1,[x,{b:y}]=[2,{b:3}],z=x+y;return v+a+z}f();", "11"),
        ("function f(){function g(){return x}let x=g()}let ok=false;try{f()}catch(e){ok=e instanceof ReferenceError}ok;", "true"),
        ("function f(a){let g;{let y=a;g=()=>y;eval('a=4')}return g()+a}f(2);", "6"),
        ("function f(){let x=1;{let y=x;function h(){return y}}return h()}f();", "1"),
        ("function f(){using a={[Symbol.dispose](){}};let x=2,y=x+1;return y;} f();", "3"),
    ]);
}

#[law]
fn js_mapped_arguments_follow_the_resolved_parameter() {
    check_js_projections(&[
        ("function f(x){let a=arguments;return function(y){x+=y;return a[0];};} let g=f(4);g(3)+':'+g(1);", "7:8"),
        ("function f(x){let a=arguments;arguments=[];x=9;return a[0];} f(2);", "9"),
        ("function f(x){delete arguments[0];arguments[0]=5;x=9;return arguments[0];} f(2);", "5"),
        ("function f(x){let a=arguments;Object.defineProperty(a,'0',{writable:false});Object.defineProperty(a,'0',{writable:true});x=8;return a[0];} f(2);", "2"),
        ("function f(x,x){arguments[0]=7;return x+':'+arguments[0];} f(2,3)+';'+f(2);", "3:7;undefined:7"),
        ("function* f(x){x++;yield arguments[0];} f(6).next().value;", "7"),
    ]);
}

#[law]
fn js_declaration_targets_follow_scope_kind() {
    check_js_projections(&[
        ("function f(x){var x=9;return arguments[0];} function g(x=0){var x=9;return arguments[0];} f(1)+':'+g(1);", "9:1"),
        ("let arguments=1; {function published(){return 7;}} globalThis.published()+arguments;", "8"),
        ("let f=()=>{{function local(){return 3;}} return local();}; f()+':'+typeof globalThis.local;", "3:undefined"),
        ("function f(x,arguments){var x;return x+arguments;} f(4,5);", "9"),
        ("function f(x){{function x(){return 0;}}{function g(){return x;}}return g();} f(7);", "7"),
        ("function f(){let a; {function g(){return 1;}a=g;} {function g(){return 2;}} return a()+':'+g();} f();", "1:2"),
        ("eval('var v=3;function read(){return v;}let onlyHere=7;'); read()+':'+typeof onlyHere+':'+(delete globalThis.v);", "3:undefined:true"),
        ("'use strict'; {function hidden(){}} typeof hidden;", "undefined"),
    ]);
}

#[law]
fn js_hoisted_scope_and_argument_mapping() {
    check_js_projections(&[
        ("let arguments=6; var a=7; function f(){return a;} arguments+globalThis.a+globalThis.f();", "20"),
        ("class C {constructor(x){var a=x;this.v=a+arguments[0];}} new C(3).v+':'+typeof a;", "6:undefined"),
        ("function f(x){'use strict'; {function y(){}} x++; return typeof y+':'+arguments[0];} f(3);", "undefined:3"),
        ("function f(x){return g(); function g(){return x+1;} function g(){return x+2;}} f(3);", "5"),
        ("function f(x){arguments[0]=7; return x;} function g(x=1){arguments[0]=7;return x;} f(3)+':'+g(3);", "7:3"),
        ("function f(x){'use strict'; eval('var y=2'); return typeof y;} f(3);", "undefined"),
        ("let a,b; async function f(x){x++;a=arguments[0];} async function g(x){'use strict';x++;b=arguments[0];} f(4); g(4); a+':'+b;", "5:4"),
    ]);
}

#[law]
fn js_parameter_and_completion_scopes() {
    check_js_projections(&[
        ("let f=(a,b,c)=>()=>a+':'+b+':'+c;let first=f(1,2);f(3,4,5);first();", "1:2:undefined"),
        ("class C{constructor(a,b,c){this.read=()=>a+':'+b+':'+c;}} new C(1,2,3).read();", "1:2:3"),
        ("const f=({x:a=1},[b=a],...r)=>a+b+r[0];f({},[],3);", "5"),
        ("class C{constructor({x:a=3},...r){this.s=a+r[0];}} new C({},5).s;", "8"),
        ("const f=(x=y,y=1)=>x; let t=false;try{f();}catch(e){t=e instanceof ReferenceError;} t;", "true"),
        ("function* g([x],{y=x},...r){yield y+r[0];}g([5],{},6).next().value;", "11"),
        ("function f(x){var x; return x;} f(7);", "7"),
        ("function f(arguments=7){var arguments; return arguments;} f()+':'+f(4);", "7:4"),
        ("function f(){let a=()=>arguments[0], b=()=>{var arguments;return typeof arguments;};return a()+':'+b();} f(8);", "8:undefined"),
        ("let saved; async function f(){var arguments; saved=arguments[0];} f(9); saved;", "9"),
        ("function* g(){var arguments; yield arguments[0];} g(5).next().value;", "5"),
        ("function f(){var arguments; return arguments[0];} f(8);", "8"),
        ("function f(x){function g(){var x; return typeof x;} return g()+':'+x;} f(9);", "undefined:9"),
        ("function f(x){eval('var x=4'); return (delete x)+':'+x;} f(3);", "false:4"),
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

#[law]
fn js_named_and_ordinary_jump_targets() {
    check_js_projections(&[
        ("let n=0;while(n<3){n++;outer:{break;}n+=10;}n;", "1"),
        ("let n=0;outer:for(let i=0;i<4;i++){inner:{if(i===1)break outer;if(i===0)break inner;}n++;}n;", "1"),
        ("let a=[];outer:inner:for(let i=0;i<4;i++){a.push(()=>i);if(i===0)continue inner;if(i===1)continue outer;break outer;}a.map(f=>f()).join(',');", "0,1,2"),
        ("let a=[];a1:a2:for(let x of [1,2,3]){for(let y of [4,5]){a.push(x+y);if(x===1)continue a1;if(x===2)continue a2;}}a.join(',');", "5,6,7,8"),
        ("let s='';outer:for(let k in {a:1,b:2}){for(;;){s+=k;continue outer;}}s;", "ab"),
        ("let n=0;outer:do{n++;if(n<3)continue outer;break;}while(true);n;", "3"),
        ("let i=0;outer:while(i<3){i++;try{continue outer;}finally{if(i===2)break outer;}}i;", "2"),
    ]);
}

#[law]
fn js_loop_binding_layouts() {
    check_js_projections(&[
        ("let n=0,t=0;do{n++;}while(++t<1);while(++t<2)n++;n+':'+t;", "1:2"),
        ("let n=0,t=0;do{n++;if(n===2)continue;if(n===4)break;}while(++t<10);n+':'+t;", "4:3"),
        ("let i=0,s=0;for(i=1;i<4;i++)s+=i;for(const x=3;s<10;)s+=x;s;", "12"),
        ("function f(n){for(var i=0;;++i)if(i===n)return i;}f(17);", "17"),
        ("let fs=[];for(const {x:[a,b=a+1]} of [{x:[2]},{x:[5]}])fs.push(()=>a+b);fs[0]()+':'+fs[1]();", "5:11"),
        ("function* g(){for(let [a=yield 3,b=a+1] of [[]])yield a+b;}let it=g();it.next().value+':'+it.next(6).value;", "3:13"),
        ("let o=Object.create({x:1,y:2});Object.defineProperty(o,'x',{value:3});o.a=4;o.b=5;let r='';for(let k in o){r+=k;delete o.b;}r;", "ay"),
        ("function f(xs){let a=[];for(let x of xs){a.push(()=>++x);}return a;}let a=f([2,7]);a[0]()+':'+a[1]()+':'+a[0]();", "3:8:4"),
        ("function f(xs){for(let xs of xs){} }try{f([1]);}catch(e){e.name;}", "ReferenceError"),
        ("function f(o){let a=[];for(const k in o){a.push(()=>k);}return a[0]()+a[1]();} f({a:0,b:0});", "ab"),
        ("function* g(xs){for(let x of xs){yield ()=>x;}}let it=g([4,9]),a=it.next().value,b=it.next().value;a()+':'+b();", "4:9"),
        ("let f=[];for(let i=0,j=2;i<3;i++,j+=2){f.push(()=>i+j);if(i===1)continue;j++;}f.map(g=>g()).join(',');", "3,6,10"),
        ("let r;try{throw {a:3,b:4};}catch({a,b}){r=a*10+b;}r;", "34"),
        ("let r;for(let a=1,[b,c]=[a+1,3];a<2;a++){r=a*100+b*10+c;}r;", "123"),
        ("function* g(){for(const x of [3]){try{throw x;}catch(y){yield y+1;}}}g().next().value;", "4"),
        ("let r=0;for(let [a,b] of [[2,3],[4,5]]){r+=a*b;}r;", "26"),
        ("let r;for(const x in {foo:4})r=x;r;", "foo"),
        ("let a=[],i=8; for(let [i,j]=[0,2],k=3;i<3;i++,j+=2){k++;a.push(()=>i+10*j+100*k);} i+':'+a.map(f=>f()).join(',');", "8:420,541,662"),
        ("let f=[],u=[]; for(let i=0,init=()=>i;i<2;u.push(()=>i),i++){f.push(()=>i);f.push(init);} f.map(g=>g()).join(',')+':'+u.map(g=>g()).join(',');", "0,0,1,0:1,2"),
        ("let f=[]; outer: for(let i=0;i<3;i++){for(let j=0;j<2;j++){if(j) continue outer; f.push(()=>i);}} f.map(g=>g()).join(',');", "0,1,2"),
        ("let sum=0; for(let {}={};sum<3;sum++){} sum;", "3"),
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
    let compiler = project::mixed_compiler(&QC, &crate::qc::algebra::source).unwrap().blocks;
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

/// Each AWFY program's first projection: its report line and whether it keeps the law.
fn lua_first_lines() -> Vec<(String, bool)> {
    crate::parallel::map(&awfy_names(), |name| report_awfy(Projection::First, name))
}

/// The first projection of lua-interp on AWFY: the residual prints the expected output in no more
/// instructions than lua.qc's compile of the same program.
#[law]
fn lua_first_projection() {
    let results = lua_first_lines();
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
    for (src, code) in FrontEnd::Js.p1().unwrap() {
        rows.push((format!("JS P1  {src}"), residues(&code)));
    }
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


// The typed Jones table: the five bullets of typed Jones optimality per front end. Each cell is a
// count of what its bullet forbids, so every cell must be zero.

/// A front end of the table: its interpreter, and the name its residual functions carry (`qc%…`).
#[derive(Clone, Copy)]
enum FrontEnd {
    Qc,
    Js,
    Lua,
}

impl FrontEnd {
    const ALL: [FrontEnd; 3] = [FrontEnd::Qc, FrontEnd::Js, FrontEnd::Lua];

    fn name(self) -> &'static str {
        match self {
            FrontEnd::Qc => "qc",
            FrontEnd::Js => "js",
            FrontEnd::Lua => "lua",
        }
    }

    fn interp(self) -> &'static Interpreter {
        match self {
            FrontEnd::Qc => &QC,
            FrontEnd::Js => &project::JS_INTERP,
            FrontEnd::Lua => &project::LUA_INTERP,
        }
    }

    /// The P1 residuals over the front end's law corpus, as (program, residual text), made once.
    fn p1(self) -> Result<Vec<(String, String)>, String> {
        TJ_P1.get(self.name().to_string(), || match self {
            FrontEnd::Qc => qc_p1_texts(),
            FrontEnd::Js => crate::parallel::map(JS_CORPUS, |&(src, _, _)| {
                let mut vm = js_vm();
                let ast = js::source(&mut vm, src, "test.js").map_err(|e| format!("JS parse on `{src}`: {e}"))?;
                let residual = project::first(&mut vm, &project::JS_INTERP, ast).map_err(|e| format!("JS P1 on `{src}`: {e}"))?;
                Ok((src.to_string(), text(&mut vm, residual)))
            }).into_iter().collect(),
            FrontEnd::Lua => crate::parallel::map(&awfy_names(), |n| awfy_residual_text(Projection::First, n).map(|t| (n.clone(), t))).into_iter().collect(),
        })
    }

    /// Bullet 1: the static-path binding-time violations of the interpreter's declarations.
    fn bt_static(self) -> Result<usize, String> {
        match self {
            FrontEnd::Qc => {
                let (mut vm, _) = vm_with_mix()?;
                let program = data(&mut vm, QC_PROGRAMS[0].0)?;
                vm.root_forever(program);
                let interp = data(&mut vm, &QC_INTERP)?;
                vm.root_forever(interp);
                let svals = list(&mut vm, &[program]);
                bt_static_count(&mut vm, interp, QC.program, svals, QC.name)
            }
            FrontEnd::Js => {
                let mut vm = js_vm();
                let (src, _, _) = JS_CORPUS[0];
                let ast = js::source(&mut vm, src, "test.js")?;
                vm.root_forever(ast);
                let prog = data(&mut vm, &sources(project::JS_INTERP.source)?)?;
                let svals = list(&mut vm, &[ast]);
                bt_static_count(&mut vm, prog, project::JS_INTERP.program, svals, "js")
            }
            FrontEnd::Lua => {
                use super::lua_cost::{LUA_INTERP, lua_vm};
                let mut vm = lua_vm(b"");
                let chunk = crate::lua::load::source(&mut vm, b"print(1 + 2)", "test.lua")?;
                vm.root_forever(chunk);
                let prog = data(&mut vm, &LUA_INTERP)?;
                let svals = list(&mut vm, &[chunk]);
                bt_static_count(&mut vm, prog, "li-run", svals, "lua")
            }
        }
    }

    /// Bullet 2: the generic operations on statically typed operands, summed over the P1 residuals.
    fn typed(self) -> Result<usize, String> {
        Ok(self.p1()?.iter().map(|(_, t)| residues(t).total).sum())
    }

    /// Bullets 3 and 4: the dispatch and boxing each P1 residual keeps, one entry per program.
    fn residual_metrics(self) -> Result<Vec<(String, Dispatch)>, String> {
        let names = source_names(self.interp())?;
        self.p1()?.iter().map(|(p, t)| Ok((p.clone(), residual_dispatch(&names, self.name(), t)?))).collect()
    }

    /// Bullet 5: the P2 residuals that differ from P1 (for JS, every P2 gap of `js_projection_gaps`).
    fn p2_gaps(self) -> Result<usize, String> {
        match self {
            FrontEnd::Qc => {
                let p1 = self.p1()?;
                let (mut vm, _) = vm_with_mix()?;
                let compiler = project::mixed_compiler(&QC, &crate::qc::algebra::source)?.blocks;
                let compile = pinned(&mut vm, |vm, r| project::load_blocks(vm, r, &compiler, "qcc"));
                Ok(p1.iter().filter(|(src, t)| {
                    let prog = data(&mut vm, src).unwrap_or_else(|e| panic!("{e}"));
                    let residual = generate(&mut vm, compile, prog, QC.name);
                    text(&mut vm, residual) != *t
                }).count())
            }
            FrontEnd::Js => Ok(js_projection_gaps(&js_semantic_cases()).len()),
            FrontEnd::Lua => {
                let p1 = self.p1()?;
                let differ = crate::parallel::map(&p1, |(name, t)| awfy_residual_text(Projection::Second, name).map_or(true, |p2| p2 != *t));
                Ok(differ.iter().filter(|&&d| d).count())
            }
        }
    }

    /// Bullet 6 (JS and Lua): the programs whose P1 is over the direct compiler's bound. QC has no
    /// bound of its own: its first projection is checked to equal the direct compiler's instructions.
    fn bound_over(self) -> Option<usize> {
        match self {
            FrontEnd::Qc => None,
            FrontEnd::Js => Some(js_first_outcomes().iter().filter(|(row, _, over)| *over || row.is_none()).count()),
            FrontEnd::Lua => Some(lua_first_lines().iter().filter(|(_, ok)| !*ok).count()),
        }
    }
}

/// The P1 residuals of the QC corpus.
fn qc_p1_texts() -> Result<Vec<(String, String)>, String> {
    let (mut vm, _) = vm_with_mix()?;
    QC_PROGRAMS
        .iter()
        .map(|&(src, _)| {
            let prog = data(&mut vm, src)?;
            let residual = project::first(&mut vm, &QC, prog)?;
            Ok((src.to_string(), text(&mut vm, residual)))
        })
        .collect()
}

/// The static-path count of a binding-time check: its violations, classified by mix's root report.
fn bt_static_count(vm: &mut Vm, prog: Value, entry: &str, svals: Value, prefix: &str) -> Result<usize, String> {
    let lines = bt_violation_lines(vm, prog, entry, svals, prefix)?;
    Ok(report_bt_roots(vm, lines.len()))
}

/// Each front end's P1 residuals, made once per process.
static TJ_P1: Memo<Result<Vec<(String, String)>, String>> = Memo::new();

/// What a residual keeps of its interpreter. The walkers are calls to functions the interpreter's
/// sources define (other than env operations), and to the residual's own specializations of them
/// (named `prefix%hash`); the env operations are calls by name; the tags are string compares
/// against an AST tag; the fields are integer-index reads (`get` of a node's field); the boxes are
/// cells nothing assigns with `cell-set!` (approximation: by binding name, no shadowing).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Dispatch {
    pub walkers: usize,
    pub env: usize,
    pub tags: usize,
    pub fields: usize,
    pub boxes: usize,
}

impl Dispatch {
    fn dispatch(&self) -> usize {
        self.walkers + self.env + self.tags + self.fields
    }
}

impl std::ops::AddAssign for Dispatch {
    fn add_assign(&mut self, o: Dispatch) {
        self.walkers += o.walkers;
        self.env += o.env;
        self.tags += o.tags;
        self.fields += o.fields;
        self.boxes += o.boxes;
    }
}

/// The operations that read or write an environment by name: interp-core's, and each language's
/// own wrappers (`ji-lookup`, `li-var`, `li-set`, `li-fact`, `qi-set`).
const ENV_OPS: &[&str] = &[
    "ic-lookup", "ic-has?", "ic-extend", "ic-facts", "ic-var", "ic-set", "ic-bind", "ji-lookup", "li-var", "li-set", "li-fact", "qi-set",
];

/// The names an interpreter's sources define, and the AST tags they compare (`(= tag "Name")`).
#[derive(Default)]
pub(crate) struct SourceNames {
    defined: HashSet<String>,
    tags: HashSet<String>,
}

fn source_names(interp: &Interpreter) -> Result<SourceNames, String> {
    let src = sources(interp.source)?;
    let mut b = Blocks::default();
    let program = read_all(&mut b, src.as_bytes())?;
    let mut names = SourceNames::default();
    let mut stack = vec![program];
    while let Some(e) = stack.pop() {
        let Some(items) = b.list(e) else { continue };
        stack.extend_from_slice(items);
        match b.form(e) {
            Some(("define", [head, ..])) => {
                if let Some((name, _)) = b.form(*head) {
                    names.defined.insert(name.to_string());
                }
            }
            Some(("=", [x, y])) => {
                for (tag, lit) in [(x, y), (y, x)] {
                    if let (true, Some(s)) = (is_tag_expr(&b, *tag), str_lit(&b, *lit)) {
                        names.tags.insert(String::from_utf8_lossy(s).into_owned());
                    }
                }
            }
            _ => {}
        }
    }
    Ok(names)
}

/// The bytes of a string literal: a bare string (in quoted data) or the `(quote "s")` the reader
/// makes of a string in source.
fn str_lit(b: &Blocks, e: Ref) -> Option<&[u8]> {
    match b.atom(e) {
        Atom::Str(s) => Some(s),
        _ => match b.quoted(e).map(|x| b.atom(x)) {
            Some(Atom::Str(s)) => Some(s),
            _ => None,
        },
    }
}

/// Whether `e` reads an AST tag: the symbol `tag`, `(get x 1)` (a node's tag), or `(ast-tag x)`.
fn is_tag_expr(b: &Blocks, e: Ref) -> bool {
    b.sym(e) == Some("tag")
        || matches!(b.form(e), Some(("get", [_, k])) if matches!(b.atom(*k), Atom::Int(1)))
        || matches!(b.form(e), Some(("ast-tag", _)))
}

/// What a residual keeps of its interpreter (see `Dispatch`), read from its Blocks: quoted data is
/// not code, and a binder's own names (a definition's name, its parameters, a let's bound names) are
/// not calls. A specialized interpreter function (`prefix%hash`) is a walker: its body's AST reads
/// count as fields. `prefix` is the front end's name.
fn residual_dispatch(names: &SourceNames, prefix: &str, text: &str) -> Result<Dispatch, String> {
    let mut b = Blocks::default();
    let program = read_all(&mut b, text.as_bytes())?;
    let specialized = format!("{prefix}%");
    // The residual's entry is its last form, a bare name: the program itself, not a walker.
    let entry = b.list(program).and_then(|forms| forms.last().copied()).and_then(|e| b.sym(e));
    let is_walker_name = |s: &str| Some(s) != entry && s.strip_prefix(&specialized).is_some_and(|rest| rest.chars().any(char::is_alphabetic));
    let mut d = Dispatch::default();
    let (mut cells, mut bound_cells, mut assigned) = (0usize, Vec::new(), HashSet::new());
    let mut stack = vec![(program, false)];
    while let Some((e, in_walker)) = stack.pop() {
        let Some(items) = b.list(e) else { continue };
        let Some((head, args)) = b.form(e) else {
            stack.extend(items.iter().map(|&x| (x, in_walker)));
            continue;
        };
        if head == "quote" {
            continue;
        }
        if ENV_OPS.contains(&head) {
            d.env += 1;
        } else if names.defined.contains(head) || is_walker_name(head) {
            d.walkers += 1;
        }
        match head {
            "cell" => cells += 1,
            "cell-set!" => {
                if let Some(name) = args.first().and_then(|&n| b.sym(n)) {
                    assigned.insert(name.to_string());
                }
            }
            "=" if tag_compare(&b, names, args) => d.tags += 1,
            "get" | "rawget" if in_walker && matches!(args, [_, k] if matches!(b.atom(*k), Atom::Int(_))) => d.fields += 1,
            _ => {}
        }
        // Binders: their names are not calls, and their bound cells are recorded.
        let mut kids: Vec<(Ref, bool)> = Vec::new();
        match head {
            "define" | "fn" => {
                let walker = in_walker || (head == "define" && args.first().and_then(|&spec| b.form(spec)).is_some_and(|(name, _)| is_walker_name(name)));
                kids.extend(args.get(1..).unwrap_or_default().iter().map(|&x| (x, walker)));
            }
            "let" | "let*" | "letrec*" => {
                for &pair in args.first().and_then(|&spec| b.list(spec)).unwrap_or_default() {
                    if let Some(&[name, init]) = b.list(pair) {
                        kids.push((init, in_walker));
                        if let (Some(("cell", _)), Some(name)) = (b.form(init), b.sym(name)) {
                            bound_cells.push(name.to_string());
                        }
                    }
                }
                kids.extend(args.get(1..).unwrap_or_default().iter().map(|&x| (x, in_walker)));
            }
            "for" => {
                kids.extend(args.first().and_then(|&spec| b.list(spec)).and_then(|s| s.get(1..)).unwrap_or_default().iter().map(|&x| (x, in_walker)));
                kids.extend(args.get(1..).unwrap_or_default().iter().map(|&x| (x, in_walker)));
            }
            _ => kids.extend(args.iter().map(|&x| (x, in_walker))),
        }
        stack.extend(kids);
    }
    let assigned_bindings = bound_cells.iter().filter(|n| assigned.contains(*n)).count();
    d.boxes = cells.saturating_sub(assigned_bindings);
    Ok(d)
}

/// Whether the arguments of an `=` compare an AST tag with a tag name: one operand is a node's tag
/// read `(get x 1)` or a tag variable (`tag%n`, the interpreter's own `tag`), the other a name the
/// interpreter's sources compare tags with.
fn tag_compare(b: &Blocks, names: &SourceNames, args: &[Ref]) -> bool {
    let tag_operand = |&e: &Ref| b.sym(e).is_some_and(|s| s.starts_with("tag%")) || matches!(b.form(e), Some(("get", [_, k])) if matches!(b.atom(*k), Atom::Int(1)));
    let name_operand = |&e: &Ref| str_lit(b, e).is_some_and(|s| names.tags.contains(&*String::from_utf8_lossy(s)));
    matches!(args, [x, y] if (tag_operand(x) && name_operand(y)) || (name_operand(x) && tag_operand(y)))
}

/// The dispatch and boxing of a front end's residuals, summed over its programs.
fn total(metrics: &[(String, Dispatch)]) -> Dispatch {
    metrics.iter().fold(Dispatch::default(), |mut acc, (_, d)| {
        acc += *d;
        acc
    })
}

/// Dispatch and boxing of a front end's P1 residuals must be zero: no walker, env operation, tag
/// compare or AST read survives, and no cell is unassigned.
fn residual_law(fe: FrontEnd, boxing: bool) {
    let metrics = fe.residual_metrics().unwrap_or_else(|e| panic!("{e}"));
    let total = total(&metrics);
    let lines: Vec<String> = metrics
        .iter()
        .filter(|(_, d)| if boxing { d.boxes != 0 } else { d.dispatch() != 0 })
        .map(|(p, d)| format!("{p}: walkers {} env {} tags {} fields {} boxes {}", d.walkers, d.env, d.tags, d.fields, d.boxes))
        .collect();
    let (count, what) = if boxing { (total.boxes, "unassigned cells (boxing)") } else { (total.dispatch(), "interpreter dispatch") };
    assert!(count == 0, "{} residual has {count} {what}:\n{}", fe.name(), lines.join("\n"));
}

#[law]
fn qc_residual_dispatch() {
    residual_law(FrontEnd::Qc, false);
}

#[law]
fn js_residual_dispatch() {
    residual_law(FrontEnd::Js, false);
}

#[law]
fn lua_residual_dispatch() {
    residual_law(FrontEnd::Lua, false);
}

#[law]
fn qc_residual_boxing() {
    residual_law(FrontEnd::Qc, true);
}

#[law]
fn js_residual_boxing() {
    residual_law(FrontEnd::Js, true);
}

#[law]
fn lua_residual_boxing() {
    residual_law(FrontEnd::Lua, true);
}

/// One front end's row of the table.
struct TableRow {
    name: &'static str,
    bt: usize,
    typed: usize,
    dispatch: Dispatch,
    bound: Option<usize>,
    p2: usize,
    p3: usize,
}

impl TableRow {
    fn of(fe: FrontEnd, p3: &[(&'static str, String)]) -> Result<TableRow, String> {
        let dispatch = total(&fe.residual_metrics()?);
        Ok(TableRow {
            name: fe.name(),
            bt: fe.bt_static()?,
            typed: fe.typed()?,
            dispatch,
            bound: fe.bound_over(),
            p2: fe.p2_gaps()?,
            p3: p3.iter().filter(|(tag, _)| *tag == fe.name() || *tag == "cogen").count(),
        })
    }

    /// Each cell that is not zero, as a failure line.
    fn failures(&self) -> Vec<String> {
        let cells = [
            ("BT static-path violations", self.bt),
            ("typed residues", self.typed),
            ("dispatch", self.dispatch.dispatch()),
            ("boxing", self.dispatch.boxes),
            ("P1 bound over", self.bound.unwrap_or(0)),
            ("P1==P2 gaps", self.p2),
            ("P3 fixed point", self.p3),
        ];
        cells.iter().filter(|(_, n)| *n != 0).map(|(what, n)| format!("{}: {what} {n}", self.name)).collect()
    }
}

/// The typed Jones table: one row per front end, every cell a count that must be zero. A front end
/// whose measurement fails is a failure of its row.
#[law]
fn typed_jones_table() {
    let p3 = third_projection_gaps();
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    for fe in FrontEnd::ALL {
        match TableRow::of(fe, &p3) {
            Ok(row) => rows.push(row),
            Err(e) => failures.push(format!("{}: measurement failed: {}", fe.name(), e.lines().next().unwrap_or(""))),
        }
    }
    let mut out = String::from("typed Jones table (every cell must be 0)\n");
    out += "front  BT-static  typed  dispatch(walk env tag fld)  boxing  P1-bound  P1==P2  P3\n";
    for r in &rows {
        let bound = r.bound.map_or("n/a".to_string(), |n| n.to_string());
        out += &format!(
            "{:<6} {:>9} {:>6}  {:>8} ({} {} {} {})  {:>6}  {:>8}  {:>6}  {:>3}\n",
            r.name, r.bt, r.typed, r.dispatch.dispatch(), r.dispatch.walkers, r.dispatch.env, r.dispatch.tags, r.dispatch.fields,
            r.dispatch.boxes, bound, r.p2, r.p3,
        );
        failures.extend(r.failures());
    }
    eprintln!("{out}");
    assert!(failures.is_empty(), "typed Jones table has non-zero cells:\n{}", failures.join("\n"));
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

    fn names(tags: &[&str]) -> super::SourceNames {
        super::SourceNames { defined: ["ic-lookup".to_string()].into(), tags: tags.iter().map(|t| t.to_string()).collect() }
    }

    #[test]
    fn residual_boxes_are_cells_nothing_assigns() {
        let n = names(&[]);
        let boxed = super::residual_dispatch(&n, "qc", "(let ((c (cell 1))) (cell-get c))").unwrap();
        assert_eq!((boxed.boxes, boxed.dispatch()), (1, 0));
        let assigned = super::residual_dispatch(&n, "qc", "(let ((c (cell 1))) (cell-set! c 2) (cell-get c))").unwrap();
        assert_eq!(assigned.boxes, 0);
        assert_eq!(super::residual_dispatch(&n, "qc", "(cell 1)").unwrap().boxes, 1);
    }

    #[test]
    fn residual_dispatch_counts_walkers_tags_and_ast_reads_not_definitions() {
        let n = names(&["Binary"]);
        // The entry is the program, not a walker; the walker's body reads a node and dispatches.
        let text = "(define (qc%ab x) (if (= (get x 1) \"Binary\") (get x 2) 0)) \
                    (define (qc%zz) (qc%ab 1)) qc%zz";
        let d = super::residual_dispatch(&n, "qc", text).unwrap();
        assert_eq!((d.walkers, d.tags, d.fields), (1, 1, 2), "{d:?}");
        // A program's own table read and its char compare are not interpreter dispatch.
        let program = "(define (qc%zz) (let ((t (table))) (if (= (get t 1) \"n\") 1 (get t 2)))) qc%zz";
        assert_eq!(super::residual_dispatch(&n, "qc", program).unwrap().dispatch(), 0);
        // An interpreter-defined function called in the residual is a walker; env operations count apart.
        let calls = "(ic-lookup e \"x\")";
        let c = super::residual_dispatch(&n, "qc", calls).unwrap();
        assert_eq!((c.env, c.walkers), (1, 0));
        let calls = "(ic-lookup e \"x\") (ic-lookup2 e)";
        assert_eq!(super::residual_dispatch(&n, "qc", calls).unwrap().env, 1);
    }

    #[test]
    fn string_literals_are_typed_data_and_malformed_text_is_rejected() {
        assert_eq!(residues("(+ \"(set! x 1)\" \"a\\\"b\")").total, 1);
        assert!(try_residues("(+ 1 2").is_err());
        assert!(try_residues("\"unterminated").is_err());
    }
}
