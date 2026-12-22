
use ql::kernel::{Value, list, read, run_source, show, source, write};

const BIG_STACK: usize = 256 << 20;

const DRIVER: [&str; 2] = ["qc/kernel/lib/table.qc", "qc/qx/main.qc"];
const SURFACE: &str = "qc/kernel/surface.qc";

fn root() -> Result<String, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    here.ancestors()
        .find(|d| d.join(DRIVER[1]).is_file())
        .map(|d| d.to_string_lossy().into_owned())
        .ok_or_else(|| format!("no {} at or above {}", DRIVER[1], here.display()))
}

fn main() {
    let exe = std::env::current_exe().map_or_else(|_| "qx".to_owned(), |p| p.to_string_lossy().into_owned());
    let run = std::thread::Builder::new().stack_size(BIG_STACK).spawn(move || {
        let root = root()?;
        ql::kernel::set_root(&root);
        let args: Vec<String> = [exe, root].into_iter().chain(std::env::args().skip(1)).collect();
        ql::kernel::sys::set_args(&args);
        drive()
    });
    if let Err(e) = run.map_err(|e| e.to_string()).and_then(|h| h.join().unwrap_or_else(|_| Err("the driver panicked".into()))) {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

fn drive() -> Result<(), String> {
    let forms = DRIVER.iter().map(|f| read(source(f)?.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
    let expansion = format!("((fn (expand) (expand (quote {}))) {})", write(&list(forms)), source(SURFACE)?);
    match run_source(write(&run_source(expansion.as_bytes())?).as_bytes())? {
        Value::Int(0) => Ok(()),
        v => Err(show(&v)),
    }
}
