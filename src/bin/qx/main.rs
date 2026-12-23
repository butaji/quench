
use ql::kernel::{Value, list, read, run_source, source, text, write};

const BIG_STACK: usize = 256 << 20;

const SURFACE: &str = "qc/kernel/surface.qc";

fn root() -> Result<String, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    here.ancestors()
        .find(|d| d.join("qc/files.qc").is_file())
        .map(|d| d.to_string_lossy().into_owned())
        .ok_or_else(|| format!("no qc/files.qc at or above {}", here.display()))
}

fn main() {
    let exe = std::env::current_exe().map_or_else(|_| "qx".to_owned(), |p| p.to_string_lossy().into_owned());
    let run = std::thread::Builder::new().stack_size(BIG_STACK).spawn(move || {
        let root = root()?;
        ql::kernel::set_root(&root);
        let args: Vec<String> = [exe, root].into_iter().chain(std::env::args().skip(1)).collect();
        ql::kernel::sys::set_args(&args);
        drive(&args[1])
    });
    if let Err(e) = run.map_err(|e| e.to_string()).and_then(|h| h.join().unwrap_or_else(|_| Err("the driver panicked".into()))) {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

/// The driver's expansion is kept by its text and qx's own build, so a start reads it instead of walking the expander.
fn drive(root: &str) -> Result<(), String> {
    let forms = ql::kernel::files("driver")?.iter().map(|f| read(source(f)?.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
    let expansion = format!("((fn (expand) (expand (quote {}))) {})", write(&list(forms)), source(SURFACE)?);
    let build = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let kept = format!("{root}/target/qx-expand/driver.{:x}.qc", std::hash::BuildHasher::hash_one(&ql::kernel::Fixed::default(), (&expansion, build)));
    let expanded = match std::fs::read(&kept) {
        Ok(b) => b,
        Err(_) => { let t = write(&run_source(expansion.as_bytes())?); let tmp = format!("{kept}.{}", std::process::id()); if std::fs::write(&tmp, &t).is_ok() { let _ = std::fs::rename(&tmp, &kept); } t.into_bytes() }
    };
    match run_source(&expanded)? {
        Value::Int(0) => Ok(()),
        v => Err(text(&v)),
    }
}
