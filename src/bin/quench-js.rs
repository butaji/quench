//! Standalone JS CLI for `v2-experimental`:
//! - Default: compiles JS AST via `qc/js-compile.qc` to native `ql::proto::Proto` bytecode,
//!   running over `qc/js-fast-rt.qc` on the shared `ql` VM (inline caches, shapes, register frames).
//! - `--ast`: runs the full ECMA-262 AST-walking interpreter (`qc/es-*.qc` + `qc/js-interp.qc`).

use std::time::Instant;

use ql::js;
use ql::qc::boot;
use ql::qc::mix::project::JS_INTERP;
use ql::qc::mix::{call, vm_with_mix};
use ql::qc::primitives::{self, take_proto};
use ql::vm::Vm;

fn load_qc(vm: &mut Vm, path: &str, name: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let kind = format!("js-fast-{name}");
    let proto = boot::cached(vm, &kind, &text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())
}

fn run_fast(path: &str, src: &str, timing: bool) -> Result<(), String> {
    let t0 = Instant::now();
    ql::qc::disk::adopt()?;
    let mut vm = Vm::new();
    ql::lib::open_all(&mut vm);
    primitives::register(&mut vm);
    js::open(&mut vm);
    let global = vm.globals();
    vm.set_global("_G", global);
    load_qc(&mut vm, "qc/js-fast-rt.qc", "js-fast-rt")?;
    let fn_meta = vm.get_global("JS-FN-META");
    vm.set_func_metatable(fn_meta);
    let str_meta = vm.get_global("JS-STR-META");
    vm.set_string_metatable(str_meta);
    let num_meta = vm.get_global("JS-NUM-META");
    vm.set_num_metatable(num_meta);
    load_qc(&mut vm, "qc/js-compile.qc", "js-compile")?;
    let t_load = Instant::now();
    let ast = js::source(&mut vm, src, path)?;
    vm.registry.push(ast);
    let t_parse = Instant::now();
    let compile_fn = vm.get_global("js-compile");
    let res = vm.call(compile_fn, &[ast]).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    let handle = res.first().copied().unwrap_or(ql::value::Value::NIL);
    let proto = take_proto(&mut vm, handle).ok_or("js-compile: no prototype")?;
    let t_compile = Instant::now();
    let f = vm.load(Box::new(proto));
    let global = vm.globals();
    let exec = vm.call(f, &[global]);
    let t_eval = Instant::now();
    vm.flush();
    if timing {
        eprintln!(
            "timing load={:.2}ms parse={:.2}ms compile={:.2}ms eval={:.2}ms",
            (t_load - t0).as_secs_f64() * 1e3,
            (t_parse - t_load).as_secs_f64() * 1e3,
            (t_compile - t_parse).as_secs_f64() * 1e3,
            (t_eval - t_compile).as_secs_f64() * 1e3,
        );
    }
    exec.map(drop).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())
}

fn run_ast(path: &str, src: &str, timing: bool) -> Result<(), String> {
    let t0 = Instant::now();
    ql::qc::disk::adopt()?;
    let (mut vm, _) = vm_with_mix()?;
    ql::lib::open_all(&mut vm);
    js::open(&mut vm);
    let sources = js::sources()?;
    js::load(&mut vm, &sources)?;
    let t_load = Instant::now();
    let ast = js::source(&mut vm, src, path)?;
    vm.registry.push(ast);
    let t_parse = Instant::now();
    let res = call(&mut vm, JS_INTERP.entry, &[ast]);
    let t_eval = Instant::now();
    vm.flush();
    if timing {
        eprintln!(
            "timing load={:.2}ms parse={:.2}ms eval={:.2}ms",
            (t_load - t0).as_secs_f64() * 1e3,
            (t_parse - t_load).as_secs_f64() * 1e3,
            (t_eval - t_parse).as_secs_f64() * 1e3,
        );
    }
    res.map(drop)
}

fn run() -> Result<(), String> {
    let timing = std::env::var_os("QUENCH_TIMING").is_some();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (use_ast, path) = match args.as_slice() {
        [flag, p] if flag == "--ast" => (true, p.as_str()),
        [p] => (false, p.as_str()),
        _ => return Err("usage: quench-js [--ast] FILE.js".into()),
    };
    let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    if use_ast { run_ast(path, &src, timing) } else { run_fast(path, &src, timing) }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("quench-js: {e}");
        std::process::exit(1);
    }
}
