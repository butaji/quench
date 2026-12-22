//! `qx`, the seed: it expands the driver (qc/qx/main.qc, on qc/kernel/lib/table.qc) with surface.qc and runs
//! it on the kernel with `(%sys-args)` = (EXE ROOT ARG...). Every command, and how it reads, expands and
//! runs programs, is the driver's; the commands are listed at the top of qc/qx/main.qc.

use ql::kernel::{Value, read, run_source, show, write};

/// The tree the QuenchCode sources are read from.
const ROOT: &str = env!("CARGO_MANIFEST_DIR");
/// The driver's files, in order.
const DRIVER: [&str; 2] = ["qc/kernel/lib/table.qc", "qc/qx/main.qc"];
const SURFACE: &str = "qc/kernel/surface.qc";

fn main() {
    let exe = std::env::current_exe().map_or_else(|_| "qx".to_owned(), |p| p.to_string_lossy().into_owned());
    let args: Vec<String> = [exe, ROOT.to_owned()].into_iter().chain(std::env::args().skip(1)).collect();
    let run = ql::big_stack().spawn(move || {
        ql::kernel::sys::set_args(&args);
        drive()
    });
    let result = run.map_err(|e| e.to_string()).and_then(|h| h.join().unwrap_or_else(|_| Err("the driver panicked".into())));
    if let Err(e) = result {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

fn source(path: &str) -> Result<String, String> {
    std::fs::read_to_string(format!("{ROOT}/{path}")).map_err(|e| format!("{path}: {e}"))
}

/// Expands the driver and runs it; its value is 0 (a failing command exits on its own).
fn drive() -> Result<(), String> {
    let mut forms = Vec::new();
    for f in DRIVER {
        forms.extend(read(source(f)?.as_bytes()).map_err(|e| format!("{f}: {e}"))?);
    }
    let program = forms.into_iter().rev().fold(Value::Nil, |tail, x| Value::Pair(std::rc::Rc::new((x, tail))));
    let expansion = format!("((fn (expand) (expand (quote {}))) {})", write(&program), source(SURFACE)?);
    match run_source(write(&run_source(expansion.as_bytes())?).as_bytes())? {
        Value::Int(0) => Ok(()),
        v => Err(show(&v)),
    }
}
