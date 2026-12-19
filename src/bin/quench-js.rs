//! Standalone JS CLI for `v2-experimental` (`qc/js-fast-rt.qc` + `qc/js-scope.qc` + `qc/js-compile.qc`).
//! Pass `--ast` to run the full ECMA-262 AST-walking interpreter (`qc/es-*.qc` + `qc/js-interp.qc`).

use std::time::Instant;

use ql::js;
use ql::qc::boot;
use ql::qc::mix::project::JS_INTERP;
use ql::qc::mix::{call, vm_with_mix};
use ql::qc::primitives::{self, take_proto};
use ql::vm::Vm;

fn load_qc(vm: &mut Vm, path: &str, name: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let proto = boot::cached(vm, &format!("js-fast-{name}"), &text, |vm| boot::bootstrap(vm, text.as_bytes(), name))?;
    let f = vm.load(Box::new(proto));
    vm.call(f, &[]).map(drop).map_err(|e| format!("{path}: {}", String::from_utf8_lossy(&vm.print_value(e))))
}

fn log_timing(label: &str, times: &[Instant]) {
    if std::env::var_os("QUENCH_TIMING").is_some() {
        let ms = |a: usize, b: usize| (times[b] - times[a]).as_secs_f64() * 1e3;
        eprintln!("{label} load={:.2}ms parse={:.2}ms tail={:.2}ms", ms(0, 1), ms(1, 2), ms(2, times.len() - 1));
    }
}

#[cfg(feature = "clif")]
fn install_clif() -> Result<(), String> {
    let dir = std::env::var("QX_OPS").unwrap_or_else(|_| ql::root().join("qc/ops").display().to_string());
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{dir}: {e}"))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "qc"))
        .collect();
    paths.sort();
    let sources: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<_, _>>()?;
    ql::vm::clif::install(&sources).map(drop)
}

fn run_fast(path: &str, src: &str, clif: bool) -> Result<(), String> {
    let t0 = Instant::now();
    #[cfg(feature = "clif")]
    if clif {
        install_clif()?;
    }
    #[cfg(not(feature = "clif"))]
    if clif {
        return Err("--clif requires feature `clif`".into());
    }
    ql::qc::disk::adopt()?;
    let mut vm = Vm::new();
    ql::lib::open_all(&mut vm);
    primitives::register(&mut vm);
    js::open(&mut vm);
    let global = vm.globals();
    vm.set_global("_G", global);
    load_qc(&mut vm, "qc/es-prim.qc", "es-prim")?;
    load_qc(&mut vm, "qc/js-fast-rt.qc", "js-fast-rt")?;
    for (g, f) in [("JS-FN-META", Vm::set_func_metatable as fn(&mut Vm, _)), ("JS-STR-META", Vm::set_string_metatable), ("JS-NUM-META", Vm::set_num_metatable)] {
        let m = vm.get_global(g);
        f(&mut vm, m);
    }
    load_qc(&mut vm, "qc/es-prim.qc", "es-prim")?;
    load_qc(&mut vm, "qc/js-re.qc", "js-re")?;
    load_qc(&mut vm, "qc/es-re.qc", "es-re")?;
    let re_init = vm.get_global("jf-re-init-fast");
    vm.call(re_init, &[]).map(drop).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())?;
    load_qc(&mut vm, "qc/js-scope.qc", "js-scope")?;
    load_qc(&mut vm, "qc/js-compile.qc", "js-compile")?;
    let t1 = Instant::now();
    let ast = js::source(&mut vm, src, path)?;
    let t2 = Instant::now();
    let compile_fn = vm.get_global("js-compile");
    let res = vm.with_roots(&[ast], |vm| vm.call(compile_fn, &[ast]).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned()))?;
    let proto = take_proto(&mut vm, res.first().copied().unwrap_or(ql::value::Value::NIL)).ok_or("js-compile: no prototype")?;
    let f = vm.load(Box::new(proto));
    let exec = vm.call(f, &[global]);
    let t3 = Instant::now();
    vm.flush();
    log_timing("timing", &[t0, t1, t2, t3]);
    exec.map(drop).map_err(|e| String::from_utf8_lossy(&vm.print_value(e)).into_owned())
}

fn run_ast(path: &str, src: &str) -> Result<(), String> {
    let t0 = Instant::now();
    ql::qc::disk::adopt()?;
    let (mut vm, _) = vm_with_mix()?;
    ql::lib::open_all(&mut vm);
    js::open(&mut vm);
    js::load(&mut vm, &js::sources()?)?;
    let t1 = Instant::now();
    let ast = js::source(&mut vm, src, path)?;
    let t2 = Instant::now();
    let res = vm.with_roots(&[ast], |vm| call(vm, JS_INTERP.entry, &[ast]));
    let t3 = Instant::now();
    vm.flush();
    log_timing("timing", &[t0, t1, t2, t3]);
    res.map(drop)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.as_slice() {
        [flag, p] if flag == "--ast" => std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}")).and_then(|s| run_ast(p, &s)),
        [flag, p] if flag == "--clif" => std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}")).and_then(|s| run_fast(p, &s, true)),
        [p] => std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}")).and_then(|s| run_fast(p, &s, false)),
        _ => Err("usage: quench-js [--clif|--ast] FILE.js".into()),
    };
    if let Err(e) = res {
        eprintln!("quench-js: {e}");
        std::process::exit(1);
    }
}
