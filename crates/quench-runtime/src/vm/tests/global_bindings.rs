//! VM regressions: global bindings.

use super::*;

#[test]
fn lane_global_undefined_reads_keep_binding_semantics() {
    // A static global read of `undefined` answers its value in the lane, while a direct
    // eval's `var undefined` and a `with` object's property still shadow it, and neither an
    // eval's own `let` nor a write to the global changes it.
    let source = r#"
      const out = [];
      function f() { eval("var undefined = 1"); let s; for (let i = 0; i < 3; i++) s = undefined; return s; }
      function g(o) { with (o) { let s; for (let i = 0; i < 3; i++) s = undefined; return s; } }
      function h() { let s = 0; for (let i = 0; i < 1000; i++) s = typeof undefined + (undefined === void 0); return s; }
      out.push(f(), g({ undefined: "w" }), g({}), h());
      (0, eval)("let undefined = 3");
      globalThis.undefined = 7; out.push(h());
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-global-undefined.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["1 w  undefinedtrue undefinedtrue"]
    );
}

#[test]
fn legacy_date_strings_parse_like_node() {
    // Node's (V8's) legacy fallback: named months, slashed dates, AM/PM, zone names,
    // GMT offsets, comments and 24:00; garbage words after numbers reject the string.
    let cases = [
        ("Aug 4 2011 10:00 PM GMT", "1312495200000"),
        ("4 August 2011 10:00 GMT", "1312452000000"),
        ("8/4/2011 10:00:30.5 PST", "1312480830500"),
        ("Tue Oct 14 2026 00:00:00 GMT+0530 (India)", "1791916200000"),
        ("Aug 4 2011 10:00 GMT+5", "1312434000000"),
        ("2011/08/04 24:00 UTC", "1312502400000"),
        ("Aug 4 2011 13:00 PM GMT", "NaN"),
        ("foo2011 GMT", "NaN"),
        ("Aug 4 2011 10:00x GMT", "NaN"),
    ];
    let source = cases
        .iter()
        .map(|(text, _)| format!("Date.parse({text:?})"))
        .collect::<Vec<_>>()
        .join(", ");
    let expected = cases.map(|(_, millis)| millis).join(",");
    assert_eq!(
        global_text(&format!("var parsed = [{source}].join();"), "parsed"),
        expected
    );
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_static_global_name_loads_keep_exact_fallbacks() {
    assert_lane_matches_interpreter(
        LANE_STATIC_GLOBAL_NAME_LOADS_KEEP_EXACT_FALLBACKS_SOURCE,
        "js-jit-general-static-names.js",
        &["nameLoadResult"],
    );
}

/// The `source` text of `lexical_slots_read_only_after_initialization_become_plain_and_keep_their_dead_zone`.
const LEXICAL_SLOTS_READ_ONLY_AFTER_INITIALIZATION_BECOME_PLAIN_AND_KEEP_THEIR_DEAD_ZONE_SOURCE:
    &str = r#"
      'use strict';
      const out = [];
      function t(f) { try { out.push(String(f())); } catch (e) { out.push(e.constructor.name + ':' + e.message); } }
      function proven() { let s = 0; for (let i = 0; i < 3; i++) { const y = i * 2; s += y; } return s; }
      t(proven);
      t(() => { const r = x; let x = 1; return r; });
      t(() => { switch (1) { case 0: let x = 1; break; case 1: return x; } });
      t(() => { const s = []; for (let i = 0; i < 2; i++) { if (i) s.push(z); let z = i; } return s; });
      t(() => { let r; try { r = w; } catch (e) { r = e.name; } let w = 3; return r + w; });
      t(() => { k = 2; let k; return k; });
      t(() => { let v; try { v = 1; } finally { v += 1; } return v; });
      t(() => { for (let x of [x]) {} });
      print(out.join('|'));
    "#;

#[test]
fn lexical_slots_read_only_after_initialization_become_plain_and_keep_their_dead_zone() {
    let source =
        LEXICAL_SLOTS_READ_ONLY_AFTER_INITIALIZATION_BECOME_PLAIN_AND_KEEP_THEIR_DEAD_ZONE_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lexical-initialization.js").unwrap();
    program.compile_released();
    let proven = program
        .functions
        .iter()
        .find(|function| {
            function
                .name
                .is_some_and(|atom| program.atoms[atom as usize] == *"proven")
        })
        .unwrap();
    assert!(
        proven
            .instructions()
            .all(|instruction| !instruction.op().is_relocatable_local_access()),
        "every lexical slot of `proven` is read after its initialization"
    );
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["6|ReferenceError:Cannot access 'x' before initialization|\
          ReferenceError:Cannot access 'x' before initialization|\
          ReferenceError:Cannot access 'z' before initialization|ReferenceError3|\
          ReferenceError:Cannot access 'k' before initialization|2|\
          ReferenceError:Cannot access 'x' before initialization"]
    );
}

#[test]
fn typeof_against_typeof_compares_like_the_names() {
    // `typeof a === typeof b` and its other equality forms compare the names' indices
    // (`typeof_test`); results and operand order match Node's (v22).
    let source = r#"
const vals = [1, 1.5, "s", true, null, undefined, {}, [], () => 1, Symbol("x"), 10n, NaN, function(){}, new Proxy({}, {}), new Proxy(function(){}, {})];
const out = [];
for (const a of vals) for (const b of vals) out.push(typeof a === typeof b ? 1 : 0, typeof a != typeof b ? 1 : 0, (typeof a == typeof b) + 0, (typeof a !== typeof b) + 0);
let order = []; const t = { get x() { order.push("x"); return 1; }, get y() { order.push("y"); return "s"; } };
out.push(typeof t.x === typeof t.y, order.join(""));
out.push(typeof undeclaredName === typeof undefined, typeof undeclaredName !== typeof notDeclaredEither);
if (typeof vals[0] === typeof vals[1]) out.push("if-same"); if (!(typeof vals[0] !== typeof vals[2])) out.push("bad"); else out.push("if-diff");
print(JSON.stringify(out));
"#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "typeof-pairs.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"[1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,0,1,0,1,0,1,0,1,1,0,1,0,0,1,0,1,1,0,1,0,false,"xy",true,false,"if-same","if-diff"]"#
        ]
    );
}

/// The `first` text of `global_reads_follow_redefinition_deletion_accessors_and_later_lexical_declarations`.
const GLOBAL_READS_FOLLOW_REDEFINITION_DELETION_ACCESSORS_AND_LATER_LEXICAL_DECLARATIONS_FIRST:
    &str = r#"
function hot(read) { var s = 0; for (var i = 0; i < 2000; i++) s = (s + read()) | 0; return s; }
function check(got, want, what) { if (got !== want) throw Error(what + ': ' + got + ' !== ' + want); }
function thrown(f) { try { f(); return 'none'; } catch (e) { return e.constructor.name; } }
var V = 1;
function readV() { return V; }
check(hot(readV), 2000, 'var');
V = 2;
check(hot(readV), 4000, 'var redefined');
globalThis.G = 1;
function readG() { return G; }
check(hot(readG), 2000, 'property');
globalThis.G = 2;
check(hot(readG), 4000, 'property redefined');
Object.defineProperty(globalThis, 'G', { value: 3, writable: false, configurable: true });
check(hot(readG), 6000, 'defineProperty data');
Object.defineProperty(globalThis, 'G', { get() { return 4; }, configurable: true });
check(hot(readG), 8000, 'getter');
Object.defineProperty(globalThis, 'G', { value: 5, writable: true, configurable: true });
check(hot(readG), 10000, 'getter replaced by data');
globalThis.S = 1;
function readS() { return S === undefined ? 7 : S; }
check(hot(readS), 2000, 'before setter');
var stored = 0;
Object.defineProperty(globalThis, 'S', { set(v) { stored = v; }, configurable: true });
check(hot(readS), 14000, 'setter without getter');
S = 9;
check(stored, 9, 'setter called');
delete globalThis.G;
check(thrown(function () { hot(readG); }), 'ReferenceError', 'deleted');
function typeofH() { return typeof H === 'undefined' ? 1 : 2; }
check(hot(typeofH), 2000, 'typeof absent');
globalThis.H = 0;
check(hot(typeofH), 4000, 'typeof present');
globalThis.G = 6;
for (var k = 0; k < 50; k++) globalThis['extra' + k] = k;
check(hot(readG), 12000, 'other globals added');
globalThis.L = 10;
function readL() { return L; }
check(hot(readL), 20000, 'before lexical');
globalThis.K = 1;
function readK() { return K; }
check(hot(readK), 2000, 'before const');
globalThis.C = 1;
function readC() { return C; }
check(hot(readC), 2000, 'before class');
function readE() { return typeof E === 'undefined' ? -1 : E; }
check(hot(readE), -2000, 'before eval var');
globalThis.W = 1;
function withRead(o) { with (o) { return W; } }
check(hot(function () { return withRead({}); }), 2000, 'with misses');
check(hot(function () { return withRead({ W: 2 }); }), 4000, 'with shadows');
"#;

#[cfg(not(quench_profiled))]
#[test]
fn global_reads_follow_redefinition_deletion_accessors_and_later_lexical_declarations() {
    // Hot reads of global bindings (`name_row`) across every change of what the
    // name resolves to; the expectations are Node's, each script run as its own global Script.
    let first =
        GLOBAL_READS_FOLLOW_REDEFINITION_DELETION_ACCESSORS_AND_LATER_LEXICAL_DECLARATIONS_FIRST;
    let later = r#"
check(thrown(function () { hot(readL); }), 'ReferenceError', 'lexical in TDZ');
const K = 40;
check(hot(readK), 80000, 'const shadows');
class C { static v = 3; }
check(hot(function () { return readC().v; }), 6000, 'class shadows');
(0, eval)('var E = 50;');
check(hot(readE), 100000, 'eval var');
check(hot(readG), 12000, 'property after lexical declarations');
"#;
    let program = Engine::specialize(first, "global-reads.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let held = |vm: &Vm| {
        vm.programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .into_iter()
            .flatten()
            .filter_map(super::super::program_store::derived_lane_view)
            .map(|view| view.held_name_hints())
            .sum::<usize>()
    };
    assert!(held(&vm) > 0, "the hot reads hold global-object hints");
    // A later Script's `let` shadows the global property; reading it first is a TDZ error.
    let error = vm
        .eval_script_source(&program, "readL(); let L = 20;", "global-lexical.js")
        .unwrap_err();
    assert!(vm.format_error(&program, &error).contains("ReferenceError"));
    // Declaring `L` cleared every hint, whatever name it holds (`Vm::note_global_lexical_names`).
    assert_eq!(held(&vm), 0);
    vm.eval_script_source(&program, later, "global-reads-later.js")
        .unwrap();
}

/// The guest source of `global_lexical_name_reads_follow_their_binding`.
const GLOBAL_LATER_READS_SOURCE: &str = r#"
function readX() { return x; }
let total = 0;
for (let i = 0; i < 2000; i++) total += readX();
x = 2;
total += readX();
let y = 5;
total += y;
let early = 'none';
function readLater() { return later; }
try { readLater(); } catch (e) { early = e.constructor.name; }
let later = 7;
total += readLater();
result = [total, early].join(' ');
"#;

#[test]
fn global_lexical_name_reads_follow_their_binding() {
    // Scripts share one realm's global lexical scope. The second script reads `x` by name (a
    // free name there) in a hot loop, reassigns it, declares `y`, and reads `later` in its TDZ;
    // the third reads `x` after the reassignment. Node prints "2014 ReferenceError 3".
    let first = Engine::specialize(
        "let x = 1; function f() { return x; } var result = f();",
        "global-lexical-names.js",
    )
    .unwrap();
    let later = GLOBAL_LATER_READS_SOURCE;
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&first).unwrap();
    vm.eval_script_source(&first, later, "global-lexical-names-later.js")
        .unwrap();
    vm.eval_script_source(
        &first,
        "let z = readX() + 1; result += ' ' + z;",
        "global-lexical-names-last.js",
    )
    .unwrap();
    let name = vm.intern_atom("result");
    let value = vm.own_property(vm.realm.globals, name).unwrap();
    assert_eq!(
        vm.to_string(&first, value).unwrap(),
        "2014 ReferenceError 3"
    );
}

#[test]
fn global_declarations_survive_abrupt_script_evaluation() {
    let program = Engine::specialize_unspecialized("", "initial-script.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let error = vm
        .eval_script_source(&program, "throw 1; let laterBinding;", "later-script.js")
        .unwrap_err();
    assert_eq!(error.thrown_value(), Some(Value::number(1.0)));
    let atom = vm.lookup_atom("laterBinding").unwrap();
    assert!(vm.realm.global_lexical_declarations.contains(&atom));
    assert_eq!(
        vm.realm.global_lexical_bindings.get(&atom),
        Some(&Value::DELETED)
    );
    // The binding stays in its dead zone for good: a later script's assignment throws, as
    // Node's `vm.runInThisContext` does ("Cannot access 'laterBinding' before initialization").
    let error = vm
        .eval_script_source(&program, "laterBinding = 2;", "assigning-script.js")
        .unwrap_err();
    assert!(vm.format_error(&program, &error).contains("ReferenceError"));
}

#[test]
fn lane_global_reads_and_coercions_like_the_interpreter() {
    // A lane body reads a global as the lane does, so a reassigned, accessor or deleted
    // global reads as the interpreter's; `j++` takes ToNumeric of its operand, a double or a
    // string, and an element read of `null` takes the interpreter's TypeError.
    let source = r#"
      globalThis.SCALE = 3; var total = 0, caught = 0;
      function step(x, n) { var s = 0; for (var i = 0; i < n; i++) { var j = x; j++; s = (s + j * SCALE) | 0; } return s; }
      function index(a, k) { return a[k]; }
      for (var k = 0; k < 3000; k++) total = (total + step(k & 7, 4)) | 0;
      SCALE = 0.5;
      for (var k = 0; k < 300; k++) total = (total + step(k + 0.25, 3)) | 0;
      Object.defineProperty(globalThis, "SCALE", { get() { return 7; }, configurable: true });
      for (var k = 0; k < 300; k++) total = (total + step("5", 2)) | 0;
      for (var k = 0; k < 3000; k++) total = (total + index([k, 2], k & 1)) | 0;
      for (var k = 0; k < 20; k++) { try { total = (total + index(null, 0)) | 0; } catch (e) { caught++; } }
      delete globalThis.SCALE;
      try { step(1, 1); } catch (e) { caught += 100; }
      globalThis.answer = total + caught;
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    // Node's answer for the same program.
    assert_eq!(run.outcome.answer_number(), Some(2506320.0));
}
