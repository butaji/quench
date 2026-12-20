//! Slice 1 tests for JS: purity of `qc/es-rt.qc`, `oxc_parser`/`oxc_semantic` syntax & early
//! errors, and direct execution via `ji-run`. The first projection of js-interp is the law
//! `jones/js_first_projection` (src/qc/mix/jones.rs).

use crate::qc::mix::jones::{eval_direct, js_vm, val_str};
use crate::value::Value;

#[test]
fn es_rt_is_pure() {
    // Reading a source checks it pure (`purity::check`).
    super::sources().expect("the JS runtime is pure QuenchCode");
}

/// The declared pure operations of the runtime (qc/mix-fold.qc: ES-PURE-FNS and ES-PURE-OPS), which mix
/// folds at specialization time: on scalar operands each one returns, returns the same value again,
/// and throws on none of them. A throw would move a run-time error to specialization time, and a
/// second, different result would make the fold wrong.
#[test]
fn es_pure_ops_are_pure_on_scalars() {
    use crate::qc::mix::call;
    fn names(vm: &mut crate::vm::Vm, global: &str) -> Vec<String> {
        let t = vm.get_global(global);
        let mut out = Vec::new();
        let mut i = 1;
        loop {
            let v = vm.index_value(t, Value::int(i)).expect("pure operation list");
            let Some(bytes) = vm.str_bytes(v) else { break };
            out.push(String::from_utf8_lossy(bytes).into_owned());
            i += 1;
        }
        out
    }
    let mut vm = js_vm();
    let fns = names(&mut vm, "ES-PURE-FNS");
    let ops = names(&mut vm, "ES-PURE-OPS");
    assert!(fns.len() >= 14 && ops.len() >= 18, "the declared pure sets are read: {fns:?} {ops:?}");
    // The lookup tables must cover every declared operation.
    for (global, declared) in [("PURE-FNS", &fns), ("PURE-OPS", &ops)] {
        let t = vm.get_global(global);
        for name in declared {
            let k = vm.string(name.as_bytes());
            assert!(vm.get(t, k) != Value::NIL, "mix-fold's {global} lacks the declared pure `{name}`");
        }
    }
    let mut samples = vec![Value::int(0), Value::int(3), Value::int(-7), Value::float(0.0), Value::float(-0.0), Value::float(2.5), Value::float(f64::NAN), Value::float(f64::INFINITY), Value::TRUE, Value::FALSE];
    for s in ["", "a", "12"] {
        samples.push(vm.string(s.as_bytes()));
    }
    for name in &fns {
        let arity = if name == "es-typeof" { 1 } else if name == "es-binop" { 3 } else { 2 };
        let mut argsets: Vec<Vec<Value>> = Vec::new();
        if name == "es-binop" {
            for op in &ops {
                let o = vm.string(op.as_bytes());
                for &a in &samples {
                    for &b in &samples {
                        argsets.push(vec![o, a, b]);
                    }
                }
            }
        } else {
            for &a in &samples {
                if arity == 1 {
                    argsets.push(vec![a]);
                }
                for &b in &samples {
                    if arity == 2 {
                        argsets.push(vec![a, b]);
                    }
                }
            }
        }
        for args in argsets {
            let first = call(&mut vm, name, &args).unwrap_or_else(|e| panic!("{name} throws on scalars: {}", e.lines().next().unwrap_or("")));
            let second = call(&mut vm, name, &args).expect("a second call");
            assert_eq!(val_str(&mut vm, first), val_str(&mut vm, second), "{name} is not deterministic");
        }
    }
}

#[test]
fn parse_and_early_errors() {
    let mut b = crate::block::Blocks::default();
    assert!(super::parse(&mut b, "let x = 1 + 2; x * 3;", "ok.js").is_ok());
    assert!(super::parse(&mut b, "var = 1;", "syntax.js").is_err());
    assert!(super::parse(&mut b, "\"use strict\"; let = 1;", "strict_let.js").is_err());
    assert!(super::parse(&mut b, "\"use strict\"; var eval = 1;", "strict.js").is_err());
    assert!(super::parse(&mut b, "let a = 1; let a = 2;", "redecl.js").is_err());
    assert!(super::parse(&mut b, "return 1;", "toplevel_ret.js").is_err());
}

#[test]
fn direct_core_semantics() {
    let cases = [
        ("[(-1 >>> 0), (4294967297 | 0), (-4294967297 & 255), (2147483648 | 0), (3.9 | 0)].join(',');", "4294967295,1,255,-2147483648,3"),
        ("let x=9007199254740991;x++;x++;[(2147483647*2147483647)|0,(9007199254740991+2)|0,(-9007199254740991-2)|0,x===9007199254740992].join(',');", "0,0,0,true"),
        ("[4294967296*4294967296, -2147483649*4294967296, Object.is(0 * -7, -0), Math.imul(2147483647,2147483647)].join(',');", "18446744073709552000,-9223372041149743000,true,1"),
        ("[NaN == NaN, NaN <= 0, 0 > NaN, -0 == 0, 3 >= 2.5, 3 < 2.5, Object.is(-0 - 0, -0)].join(',');", "false,false,false,true,true,false,true"),
        ("let log=''; let k=x=>({valueOf(){log+=x;return x}}); let r=(k(7)&k(3))+(k(5)-k(4)); log+':'+r;", "7354:4"),
        ("let v=9n-2n; try { v & 1; } catch(e) { String(v)+':'+e.name; }", "7:TypeError"),
        ("{ let answer = first(); function first(){return second()} function second(){return 42} answer; }", "42"),
        ("function* a(){for(let x of [2,4]){yield x; yield x+1;}} [...a()].join(',');", "2,3,4,5"),
        ("function* b(){return yield* [1,2];} let t=b();t.next().value+','+t.next().value+','+t.next().done;", "1,2,true"),
        ("function f(x){ { let x=9;x=4; } return arguments[0]; } f(3);", "3"),
        ("function* g(){yield* [1,2]; yield 3;} [...g()].join(',');", "1,2,3"),
        ("function* g(n) { let x = n + 1; yield x; return x + 1; } let it = g(4); it.next().value + it.next().value;", "11"),
        ("function* g() { yield 1; } let it = g(); it.return(42).value;", "42"),
        ("1 + 2 * 3;", "7"),
        ("\"1\" + 2;", "12"),
        ("true + 1;", "2"),
        ("null == undefined;", "true"),
        ("null === undefined;", "false"),
        ("typeof null;", "object"),
        ("typeof undefined;", "undefined"),
        ("let x = 10; { let x = 20; x; } x;", "10"),
        ("let s = 0; for (let i = 1; i <= 5; i++) { s += i; } s;", "15"),
        ("let f; let a = []; for (let i = 0, g = () => i; i < 3; ++i) { f = g; a.push(() => i); } f() + ':' + a[0]() + a[1]() + a[2]();", "0:012"),
        ("let u = []; for (let i = 0; i < 2; u.push(() => i), ++i) { continue; } u[0]() + ':' + u[1]();", "1:2"),
        ("let c = 0; while (c < 10) { c++; if (c === 4) break; } c;", "4"),
        ("let a = null ?? 42; let b = false || 7; let d = true && 9; a + b + d;", "58"),
        ("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10);", "55"),
        ("let add = (x, y) => x + y; add(3, 4);", "7"),
        ("function make(n) { return () => { n = n + 1; return n; }; } let inc = make(5); inc(); inc();", "7"),
        ("let o = { a: 1 }; o.b = 2; o.a + o.b;", "3"),
        ("let arr = [10, 20, 30]; arr[1] + arr.length;", "23"),
        ("try { throw 42; } catch (e) { e + 1; }", "43"),
        ("Math.floor(3.7);", "3"),
        ("new Date(1899, 11).getUTCFullYear();", "1899"),
        ("new Date(2020, 0, 15).toISOString();", "2020-01-15T00:00:00.000Z"),
    ];
    for (src, expected) in cases {
        let mut vm = js_vm();
        let v = eval_direct(&mut vm, src).unwrap_or_else(|e| panic!("failed on `{src}`: {e}"));
        let got = val_str(&mut vm, v);
        assert_eq!(got, expected, "direct eval of `{src}`");
    }
}

/// A yield in a nested function does not suspend its enclosing generator.
/// Unsupported statements still require fallback after an earlier yield.
#[test]
fn js_generator_scan_distinguishes_plain_and_unsupported_blocks() {
    let mut vm = js_vm();
    for (body, expected) in [
        ("try { function* inner(){yield 1;} } finally {}", Value::FALSE),
        ("try {} catch(e) { yield e; } finally {}", Value::TRUE),
        ("try { yield 1; } finally { if (true) {} }", Value::NIL),
        ("yield 1; for (let x of []) {}", Value::NIL),
        ("while(true){for(let i=0;i<2;i++){} yield 1;}", Value::TRUE),
        ("yield 1; for(;;){yield 2;}", Value::NIL),
        ("yield 1; for(;;){do{return 2}while(false)}", Value::NIL),
        ("for (let x of []) { yield x; }", Value::TRUE),
    ] {
        let src = format!("function* g(){{{body}}}");
        let ast = super::source(&mut vm, &src, "test.js").unwrap();
        vm.root_forever(ast);
        let statements = vm.block_get(ast, Value::int(2));
        let generator = vm.block_get(statements, Value::int(1));
        let block = vm.block_get(generator, Value::int(4));
        let scan = crate::qc::mix::call(&mut vm, "ji-gen-scan", &[block, Value::int(1), Value::FALSE]).unwrap();
        assert_eq!(scan, expected, "{src}");
    }
}

#[test]
fn generator_resume_and_for_of_finally_cleanup() {
    let cases = [
        (
            "function* g(){try { yield 3; } finally { yield 4; }} let q=g(); q.next().value+','+q.return(42).value+','+q.next().value;",
            "3,4,42",
        ),
        (
            "function* g() { let a = yield 1; const b = yield a; return a + b; } let it = g(); it.next(); it.next(10).value + ':' + it.next(2).value;",
            "10:12",
        ),
        (
            "function* g() { for (const x of [2, 4]) { yield x + 1; } } let a = g(), b = g(); a.next().value + ':' + b.next().value + ':' + a.next().value + ':' + a.next().done;",
            "3:3:5:true",
        ),
        (
            "function* g() { try { yield 1; throw 7; } catch (e) { yield e; } finally { yield 9; } } let it = g(); it.next(); it.next().value + ':' + it.next().value + ':' + it.next().done;",
            "7:9:true",
        ),
        (
            "function* g() { yield 1; yield 2; return 3; } let it = g(); let x = it.next(); let y = it.next(); let z = it.next(); let end = it.next(); x.value + ':' + x.done + ':' + y.value + ':' + y.done + ':' + z.value + ':' + z.done + ':' + end.value + ':' + end.done;",
            "1:false:2:false:3:true:undefined:true",
        ),
        (
            "let closed = 0; function* g() { try { yield 3; yield 4; } finally { closed++; } } let sum = 0; for (const x of g()) { sum += x; break; } sum + ':' + closed;",
            "3:1",
        ),
        (
            "let closed = 0; function* g() { try { yield 5; yield 6; } finally { closed += 10; } } try { for (const x of g()) { throw x; } } catch (e) { closed += e; } closed;",
            "15",
        ),
    ];
    for (src, expected) in cases {
        let mut vm = js_vm();
        let v = eval_direct(&mut vm, src).unwrap_or_else(|e| panic!("failed on `{src}`: {e}"));
        assert_eq!(val_str(&mut vm, v), expected, "direct generator eval of `{src}`");
    }
}

#[test]
fn global_object_semantics() {
    // Script-scope var/function names live on the global object only; lexical bindings do not.
    let mut vm = js_vm();
    let cases = [
        ("var gv = 3; globalThis.gv + 1;", "4"),
        ("function gfn(a) { return a * 2; } globalThis.gfn(4);", "8"),
        ("var cnt = 1; cnt += 2; cnt++; globalThis.cnt;", "4"),
        ("gg = 1; gg++; gg += 4; gg;", "6"),
        ("undeclaredSloppy = 9; globalThis.undeclaredSloppy;", "9"),
        ("typeof notDefinedAnywhere;", "undefined"),
        ("var [da, db] = [2, 3]; da * db;", "6"),
        ("for (var fi = 0; fi < 3; fi++) {} globalThis.fi;", "3"),
        ("var zz = 1; (function() { var zz = 2; })(); zz;", "1"),
        ("var w = 1; { function bf() { return 11; } } bf();", "11"),
        ("let lx = 8; globalThis.lx === undefined ? lx : 0;", "8"),
        ("gd = 1; delete gd; typeof gd;", "undefined"),
        ("'use strict'; try { strictUndecl = 1; 'no'; } catch (e) { e instanceof ReferenceError; }", "true"),
        ("'use strict'; var sv = 5; globalThis.sv;", "5"),
    ];
    for (src, expected) in cases {
        let v = eval_direct(&mut vm, src).unwrap_or_else(|e| panic!("failed on `{src}`: {e}"));
        let got = val_str(&mut vm, v);
        assert_eq!(got, expected, "direct eval of `{src}`");
    }
}

#[test]
fn futamura_p2_p3_compiler_matches_direct() {
    use crate::qc::boot;
    use crate::qc::mix::{project, text};
    use crate::qc::mix::project::JS_INTERP;
    use crate::value::Value;
    crate::on_big_stack(|| {
        let by_cogen = project::compiler(&JS_INTERP, &crate::qc::algebra::source).expect("P3: cogen(js-interp)");
        let mut direct_vm = js_vm();
        let mut vm = js_vm();
        let cases = [
            ("1 + 2 * 3;", "7"),
            ("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10);", "55"),
            ("function make(n) { return () => { n = n + 1; return n; }; } let inc = make(5); inc(); inc();", "7"),
            ("let o = { a: 1 }; o.b = 2; let arr = [10, 20, 30]; o.a + o.b + arr[1] + arr.length;", "26"),
        ];
        vm.rooted(|vm, r| {
            let compile = project::load_blocks(vm, r, &by_cogen.blocks, "jsc").expect("load jsc");
            for (src, expected) in cases {
                let ast = super::source(vm, src, "test.js").expect("parse");
                vm.root_forever(ast);
                let d = eval_direct(&mut direct_vm, src).unwrap_or_else(|e| panic!("direct failed on `{src}`: {e}"));
                let ds = val_str(&mut direct_vm, d);
                let residual = project::generate(vm, r, compile, ast, "js").expect("jsc generate");
                let shown_text = text(vm, residual);
                let proto = boot::residual(vm, residual, "test.js").unwrap_or_else(|e| panic!("{e}\n{shown_text}"));
                let res = boot::run(vm, proto).unwrap_or_else(|e| panic!("{}\n{shown_text}", e));
                let cs = val_str(vm, res.first().copied().unwrap_or(Value::NIL));
                assert_eq!(ds, expected, "direct mismatch on `{src}`");
                assert_eq!(cs, ds, "P2/P3 compiler mismatch on `{src}`");
            }
        });
    });
}

/// `src` through the generated compiler (the second projection, `compiled_vm`): its last form's value.
fn p2_value(src: &str) -> String {
    use crate::qc::boot;
    use crate::qc::mix::project;
    let (mut vm, compiler) = super::compiled_vm().expect("the generated JS compiler");
    let shown: Result<String, String> = vm.rooted(|vm, r| {
        let ast = super::source(vm, src, "test.js")?;
        let ast = r.push(vm, ast);
        let program = project::generate(vm, r, compiler, ast, "js")?;
        let proto = boot::residual(vm, program, "test.js")?;
        let res = boot::run(vm, proto)?;
        Ok(val_str(vm, res.first().copied().unwrap_or(Value::NIL)))
    });
    shown.unwrap_or_else(|e| panic!("{src}: {e}"))
}

#[test]
fn compiled_compiler_resolves_shadowed_undefined() {
    let src = r#"
        function read(undefined) { return undefined; }
        function make(undefined) {
            return function(x) { if (undefined == x) return undefined; return 0; };
        }
        var localValue = read(7);
        var capturedValue = make(9)(9);
        var globalValue = undefined;
        localValue + "," + capturedValue + "," + (globalValue === undefined);
    "#;
    assert_eq!(p2_value(src), "7,9,true");
}

#[test]
fn compiled_compiler_runs_in_its_own_realm() {
    assert_eq!(p2_value("var answer = 6 * 7; answer;"), "42");
}

fn run_import(dep: &str, main: &str) -> String {
    use crate::qc::mix::{call, load_source};
    let mut vm = js_vm();
    let dep = super::source_with_mode(&mut vm, dep, "dep.mjs", true).unwrap();
    vm.set_global("test-module-ast", dep);
    load_source(&mut vm, r#"(define (js-mod-load-ast spec base)
        (if (not (= base "dir/main.mjs")) (fail "wrong referring module"))
        (return spec test-module-ast))"#, "test-loader").unwrap();
    let main = super::source_with_mode(&mut vm, main, "dir/main.mjs", true).unwrap();
    vm.root_forever(main);
    let path = vm.string(b"dir/main.mjs");
    let value = call(&mut vm, "ji-run-in", &[main, path]).unwrap();
    val_str(&mut vm, value)
}

#[test]
fn imported_namespace_shares_hoisted_cells() {
    let result = run_import(
        "export let x = 1; export function inc(){ x++; } export default function read(){ return x; }",
        "import * as ns from 'dep.mjs'; import read, {x as value} from 'dep.mjs';
         let a = ns.x, failures = 0;
         try { value = 7; } catch (e) { if (e.name === 'TypeError') failures++; }
         try { ns = 7; } catch (e) { if (e.name === 'TypeError') failures++; }
         try { read = 7; } catch (e) { if (e.name === 'TypeError') failures++; }
         ns.inc(); a + ':' + ns.x + ':' + ns.default() + ':' + value + ':' + read() + ':' + failures;",
    );
    assert_eq!(result, "1:2:2:2:2:3");
}

#[test]
fn imported_classes_initialize_once_in_source_order() {
    let result = run_import(
        "export let n=0; export class A { static id=++n; }
         export default class B extends A { static id=++n; } export const same=B;",
        "import C, {A, n, same} from 'dep.mjs'; [A.id, C.id, n, same===C, C.name].join(',');",
    );
    assert_eq!(result, "1,2,2,true,B");
    assert_eq!(run_import("export default class {}", "import C from 'dep.mjs'; C.name;"), "default");
}

#[test]
fn module_rejects_conflicting_slots_before_linking() {
    let mut vm = js_vm();
    for src in ["export let x; var x = 1;", "import {x} from './dep.mjs'; var x;"] {
        assert!(super::source_with_mode(&mut vm, src, "main.mjs", true).is_err(), "{src}");
    }
}

#[test]
fn dynamic_import_uses_referring_module_and_cache() {
    let result = run_import(
        "export let x = 1; export var y = 2; var y; export const initial = read();
         export function inc(){ x++; y++; } export default function read(){ return x+y; }",
        "import * as ns from './dep.mjs'; function load(x){ return import(x); }
         ns.inc(); const again = await load('./dep.mjs');
         (ns === again) + ':' + again.x + ':' + again.y + ':' + ns.initial + ':' + again.default();",
    );
    assert_eq!(result, "true:2:3:3:5");
}
