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

/// The JS interpreter's first projection on one program: its value and the instruction count of
/// the residual (its chunk and nested functions).
pub(crate) fn eval_p1_counted(vm: &mut Vm, src: &str) -> Result<(Value, usize), String> {
    use super::project::JS_INTERP;
    use crate::qc::algebra::sources;
    let ast = js::source(vm, src, "test.js")?;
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
    let count = instructions(&proto);
    let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
    let res = vm.call(main, &[]).map_err(|e| format!("{}\n{shown_text}", shown(vm, e)))?;
    Ok((res.first().copied().unwrap_or(Value::NIL), count))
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
];

/// The first projection of js-interp against the JS direct compiler, per program: the value
/// equals direct interpretation's, and the residual's instruction count is at most js-compile's.
#[law]
fn js_first_projection() {
    let mut bad = Vec::new();
    let mut rows = Vec::new();
    for &(src, want) in JS_CORPUS {
        let mut vm = js_vm();
        let direct = match eval_direct(&mut vm, src) {
            Ok(v) => val_str(&mut vm, v),
            Err(e) => {
                bad.push(format!("direct failed on `{src}`: {e}"));
                continue;
            }
        };
        if direct != want {
            bad.push(format!("direct gives {direct} on `{src}`, want {want}"));
            continue;
        }
        let p1 = match eval_p1_counted(&mut vm, src) {
            Ok((v, n)) => (val_str(&mut vm, v), n),
            Err(e) => {
                bad.push(format!("P1 failed on `{src}`: {}", e.lines().next().unwrap_or("")));
                continue;
            }
        };
        if p1.0 != direct {
            bad.push(format!("P1 gives {} on `{src}`, direct {direct}", p1.0));
        }
        let jc = match js_compile_instructions(src) {
            Ok(n) => n,
            Err(e) => {
                bad.push(format!("js-compile failed on `{src}`: {e}"));
                continue;
            }
        };
        if p1.1 > jc {
            bad.push(format!("P1 {} > js-compile {jc} on `{src}`", p1.1));
        }
        rows.push(format!("P1 {:>6}  js-compile {:>6}  ratio {:>6.2}  {src}", p1.1, jc, p1.1 as f64 / jc.max(1) as f64));
    }
    eprintln!("js first projection, instructions (residual vs js-compile):\n{}", rows.join("\n"));
    assert!(bad.is_empty(), "{} JS programs not Jones-optimal:\n{}", bad.len(), bad.join("\n"));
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
        for &(src, want) in &JS_CORPUS[..4] {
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

}
