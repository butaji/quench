//! Slice 1 tests for JS: purity of `qc/es-rt.qc`, `oxc_parser`/`oxc_semantic` syntax & early
//! errors, direct execution via `ji-run`, and the first Futamura projection law
//! (`run(mix(js-interp, ast)) == ji-run(ast)`).

use crate::qc::algebra::sources;
use crate::qc::boot;
use crate::qc::mix::{call, compile_residual, data, list, shown, text, vm_with_mix};
use crate::qc::mix::project::JS_INTERP;
use crate::value::Value;
use crate::vm::Vm;

fn js_vm() -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    super::open(&mut vm);
    super::load(&mut vm, &super::sources().expect("read the JS sources")).expect("load the JS sources");
    vm
}

fn eval_direct(vm: &mut Vm, src: &str) -> Result<Value, String> {
    let ast = super::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    call(vm, JS_INTERP.entry, &[ast])
}

fn eval_p1(vm: &mut Vm, src: &str) -> Result<Value, String> {
    let ast = super::source(vm, src, "test.js")?;
    vm.root_forever(ast);
    let interp = sources(JS_INTERP.source)?;
    let prog = data(vm, &interp)?;
    let entry = vm.string(JS_INTERP.entry.as_bytes());
    let division = list(vm, &[Value::FALSE]);
    let svals = list(vm, &[ast]);
    let prefix = vm.string(b"js");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    vm.root_forever(residual);
    let shown_text = text(vm, residual);
    let proto = compile_residual(vm, residual, "test.js").map_err(|e| format!("{e}\n{shown_text}"))?;
    let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
    let res = vm.call(main, &[]).map_err(|e| format!("{}\n{shown_text}", shown(vm, e)))?;
    Ok(res.first().copied().unwrap_or(Value::NIL))
}

fn val_str(vm: &mut Vm, v: Value) -> String {
    let s = call(vm, "es-to-str", &[v]).expect("es-to-str");
    String::from_utf8_lossy(vm.str_bytes(s).unwrap_or(b"")).into_owned()
}

#[test]
fn es_rt_is_pure() {
    // Reading a source checks it pure (`purity::check`).
    super::sources().expect("the JS runtime is pure QuenchCode");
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
    let mut vm = js_vm();
    let cases = [
        ("1 + 2 * 3;", "7"),
        ("\"1\" + 2;", "12"),
        ("true + 1;", "2"),
        ("null == undefined;", "true"),
        ("null === undefined;", "false"),
        ("typeof null;", "object"),
        ("typeof undefined;", "undefined"),
        ("let x = 10; { let x = 20; x; } x;", "10"),
        ("let s = 0; for (let i = 1; i <= 5; i++) { s += i; } s;", "15"),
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
        let v = eval_direct(&mut vm, src).unwrap_or_else(|e| panic!("failed on `{src}`: {e}"));
        let got = val_str(&mut vm, v);
        assert_eq!(got, expected, "direct eval of `{src}`");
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
fn futamura_p1_matches_direct() {
    // Deep recursion in a debug build: run on a big stack (lib.rs `on_big_stack`).
    crate::on_big_stack(|| {
        let cases = [
            ("1 + 2 * 3;", "7"),
            ("function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10);", "55"),
            ("function make(n) { return () => { n = n + 1; return n; }; } let inc = make(5); inc(); inc();", "7"),
            ("let o = { a: 1 }; o.b = 2; let arr = [10, 20, 30]; o.a + o.b + arr[1] + arr.length;", "26"),
        ];
        for (src, expected) in cases {
            let mut vm = js_vm();
            let d = eval_direct(&mut vm, src).unwrap_or_else(|e| panic!("direct failed on `{src}`: {e}"));
            let ds = val_str(&mut vm, d);
            let p = eval_p1(&mut vm, src).unwrap_or_else(|e| panic!("P1 failed on `{src}`: {e}"));
            let ps = val_str(&mut vm, p);
            assert_eq!(ds, expected, "direct mismatch on `{src}`");
            assert_eq!(ps, ds, "P1 mismatch on `{src}`");
        }
    });
}
