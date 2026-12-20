//! Standalone JS CLI for `v2-experimental` (`qc/js-fast-rt.qc` + `qc/js-decl-walk.qc` + `qc/js-scope.qc` + `qc/js-compile.qc`).
//! Pass `--ast` to run the full ECMA-262 AST-walking interpreter (`qc/es-*.qc` + `qc/js-interp.qc`).

use std::time::Instant;

use super::{call, TrustedVmRaw};
use ql::js;
use ql::qc::mix::project::JS_INTERP;
use ql::qc::mix::vm_with_mix;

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
    if clif && !ql::vm::clif::tier_native() {
        install_clif()?;
    }
    #[cfg(not(feature = "clif"))]
    if clif {
        return Err("--clif requires feature `clif`".into());
    }
    let mut vm = js::fast_vm()?;
    let global = vm.globals();
    let t1 = Instant::now();
    let ast = js::source(&mut vm, src, path)?;
    let t2 = Instant::now();
    // SAFETY: `ast` came from `js::source` in this VM immediately above.
    let proto = unsafe { js::compile_fast_unchecked(&mut vm, ast)? };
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

pub fn command(args: &[String]) -> Result<(), String> {
    let (mode, path) = match args {
        [p] => ("", p),
        [flag, p] if matches!(flag.as_str(), "--check" | "--ast" | "--clif") => (flag.as_str(), p),
        _ => return Err("usage: qx js [--check|--clif|--ast] FILE.js".into()),
    };
    let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    match mode {
        "--check" => js::parse(&mut ql::block::Blocks::default(), &src, path).map(drop),
        "--ast" => run_ast(path, &src),
        _ => run_fast(path, &src, mode == "--clif"),
    }
}
