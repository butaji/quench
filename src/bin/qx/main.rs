
use ql::kernel::{Value, read, run_source, show, write};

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
    let run = ql::big_stack().spawn(move || {
        let root = root()?;
        let args: Vec<String> = [exe, root.clone()].into_iter().chain(std::env::args().skip(1)).collect();
        ql::kernel::sys::set_args(&args);
        drive(&root)
    });
    let result = run.map_err(|e| e.to_string()).and_then(|h| h.join().unwrap_or_else(|_| Err("the driver panicked".into())));
    if let Err(e) = result {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

fn source(root: &str, path: &str) -> Result<String, String> {
    std::fs::read_to_string(format!("{root}/{path}")).map_err(|e| format!("{path}: {e}"))
}

fn drive(root: &str) -> Result<(), String> {
    let mut forms = Vec::new();
    for f in DRIVER {
        forms.extend(read(source(root, f)?.as_bytes()).map_err(|e| format!("{f}: {e}"))?);
    }
    let program = forms.into_iter().rev().fold(Value::Nil, |tail, x| Value::Pair(std::rc::Rc::new((x, tail))));
    let expansion = format!("((fn (expand) (expand (quote {}))) {})", write(&program), source(root, SURFACE)?);
    match run_source(write(&run_source(expansion.as_bytes())?).as_bytes())? {
        Value::Int(0) => Ok(()),
        v => Err(show(&v)),
    }
}
