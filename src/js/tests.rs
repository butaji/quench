//! Slice 1 tests for JS: purity of `qc/es-rt.qc`, `oxc_parser`/`oxc_semantic` syntax & early
//! errors, direct execution via `ji-run`, and the first Futamura projection law
//! (`run(mix(js-interp, ast)) == ji-run(ast)`).

use crate::qc::algebra::{source as qc_source, sources};
use crate::qc::boot;
use crate::qc::mix::{call, compile_residual, data, list, load_source, shown, text, vm_with_mix};
use crate::qc::mix::project::JS_INTERP;
use crate::qc::purity;
use crate::value::Value;
use crate::vm::Vm;

fn js_vm() -> Vm {
    let (mut vm, _) = vm_with_mix().expect("vm_with_mix");
    crate::lib::open_all(&mut vm);
    super::open(&mut vm);
    let rt = qc_source("qc/es-rt.qc").expect("read es-rt.qc");
    load_source(&mut vm, &rt, "es-rt").expect("load es-rt.qc");
    let re = qc_source("qc/es-re.qc").expect("read es-re.qc");
    load_source(&mut vm, &re, "es-re").expect("load es-re.qc");
    let tm = qc_source("qc/es-temporal.qc").expect("read es-temporal.qc");
    load_source(&mut vm, &tm, "es-temporal").expect("load es-temporal.qc");
    let intl = qc_source("qc/es-intl.qc").expect("read es-intl.qc");
    load_source(&mut vm, &intl, "es-intl").expect("load es-intl.qc");
    let interp = sources(JS_INTERP.source).expect("read js-interp sources");
    load_source(&mut vm, &interp, "js-interp").expect("load js-interp");
    vm
}

fn eval_direct(vm: &mut Vm, src: &str) -> Result<Value, String> {
    let ast = super::source(vm, src, "test.js")?;
    vm.registry.push(ast);
    call(vm, JS_INTERP.entry, &[ast])
}

fn eval_p1(vm: &mut Vm, src: &str) -> Result<Value, String> {
    let ast = super::source(vm, src, "test.js")?;
    vm.registry.push(ast);
    let interp = sources(JS_INTERP.source)?;
    let prog = data(vm, &interp)?;
    let entry = vm.string(JS_INTERP.entry.as_bytes());
    let division = list(vm, &[Value::FALSE]);
    let svals = list(vm, &[ast]);
    let prefix = vm.string(b"js");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    vm.registry.push(residual);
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
    purity::check("qc/es-rt.qc", include_str!("../../qc/es-rt.qc")).expect("qc/es-rt.qc must be pure QuenchCode");
    purity::check("qc/es-re.qc", include_str!("../../qc/es-re.qc")).expect("qc/es-re.qc must be pure QuenchCode");
    purity::check("qc/es-temporal.qc", include_str!("../../qc/es-temporal.qc")).expect("qc/es-temporal.qc must be pure QuenchCode");
    purity::check("qc/es-intl.qc", include_str!("../../qc/es-intl.qc")).expect("qc/es-intl.qc must be pure QuenchCode");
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
fn futamura_p1_matches_direct() {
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
}
