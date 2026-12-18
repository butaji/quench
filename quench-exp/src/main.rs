//! `quench-exp script.lua [args...]`: runs a Lua program as `lua5.4 script.lua args...` does,
//! with `arg[0]` the script and `arg[1..]` its arguments. A Lua error prints to stderr and
//! exits with status 1.

use ql::Vm;
use ql::lua::load::{install, load};

/// lua.c's exit status for a script that raised an error or could not be loaded.
const FAILURE: i32 = 1;

fn run(vm: &mut Vm, args: &[String]) -> Result<(), String> {
    let script = args.first().ok_or("usage: quench-exp script.lua [args...]")?;
    let src = std::fs::read(script).map_err(|e| format!("cannot open {script}: {e}"))?;
    let arg = vm.table();
    for (i, a) in args.iter().enumerate() {
        let s = vm.string(a.as_bytes());
        vm.set(arg, ql::value::Value::int(i as i64), s).expect("an integer key");
    }
    vm.set_global("arg", arg);
    install(vm)?;
    let shown = |vm: &mut Vm, e| String::from_utf8_lossy(&vm.print_value(e)).into_owned();
    let f = load(vm, &src, script).map_err(|e| shown(vm, e))?;
    vm.call(f, &[]).map(drop).map_err(|e| shown(vm, e))
}

/// `run [--clif] script.lua args...`: `--clif` first compiles the op Blocks in `qc/ops/*.qc` with
/// Cranelift, in memory, and runs on those handlers (dev builds with the `clif` feature).
#[cfg(feature = "clif")]
fn dev_run(mut args: Vec<String>) -> Vec<String> {
    if args.first().map(String::as_str) != Some("run") {
        return args;
    }
    args.remove(0);
    if args.first().map(String::as_str) == Some("--clif-image") {
        args.remove(0);
        if let Err(e) = clif_image() {
            eprintln!("quench-exp: --clif-image: {e}");
            std::process::exit(FAILURE);
        }
    } else if args.first().map(String::as_str) == Some("--clif") {
        args.remove(0);
        if let Err(e) = clif_install() {
            eprintln!("quench-exp: --clif: {e}");
            std::process::exit(FAILURE);
        }
    }
    args
}

/// The Blocks on disk (`QX_OPS` names the directory) compiled and installed; the time on stderr
/// when `QX_TIMING` is set.
#[cfg(feature = "clif")]
fn clif_install() -> Result<(), String> {
    let dir = std::env::var("QX_OPS").unwrap_or_else(|_| "qc/ops".into());
    let start = std::time::Instant::now();
    let mut paths: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    paths.sort();
    let sources = paths.iter().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<Vec<_>, _>>()?;
    let report = ql::vm::clif::install(&sources)?;
    if std::env::var_os("QX_TIMING").is_some() {
        eprintln!("clif: {} ops compiled in {:.1} ms, {} left to the release handlers", report.compiled.len(), start.elapsed().as_secs_f64() * 1e3, report.skipped.len());
        report.skipped.iter().for_each(|(op, why)| eprintln!("  {op}: {why}"));
    }
    Ok(())
}

/// Where the test image is mapped: the address a code segment is built for (dev check of the image path).
#[cfg(feature = "clif")]
const IMAGE_BASE: usize = 0x1_0000_0000;

/// The Blocks emitted as an image for `IMAGE_BASE`, mapped there as a loader would and adopted: the
/// path the shipped binary takes, within one process.
#[cfg(feature = "clif")]
fn clif_image() -> Result<(), String> {
    let dir = std::env::var("QX_OPS").unwrap_or_else(|_| "qc/ops".into());
    let start = std::time::Instant::now();
    let mut paths: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    paths.sort();
    let sources = paths.iter().map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<Vec<_>, _>>()?;
    let image = ql::vm::clif::emit(&sources, IMAGE_BASE, None)?;
    dev_clif::map_image(IMAGE_BASE, &image)?;
    // SAFETY: the image was emitted for `IMAGE_BASE` and is mapped there.
    let n = unsafe { ql::vm::clif::adopt(IMAGE_BASE)? };
    if std::env::var_os("QX_TIMING").is_some() {
        eprintln!("clif image: {n} ops, {} bytes, emitted and adopted in {:.1} ms", image.len(), start.elapsed().as_secs_f64() * 1e3);
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "clif")]
    let args = dev_run(args);
    let mut vm = Vm::new();
    let r = run(&mut vm, &args);
    vm.flush();
    // The process exit frees the heap at once; dropping it object by object costs as much as
    // compiling the program (json.lua: 3.8M Ir).
    std::mem::forget(vm);
    if let Err(e) = r {
        eprintln!("quench-exp: {e}");
        std::process::exit(FAILURE);
    }
}
