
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
        drive([exe, root].into_iter().chain(std::env::args().skip(1)).collect())
    });
    if let Err(e) = run.map_err(|e| e.to_string()).and_then(|h| h.join().unwrap_or_else(|_| Err("the driver panicked".into()))) {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

/// qx runs its driver as an image named by the driver's text; the first run of a new driver walks it once, and the walked driver checks and builds that image.
fn drive(args: Vec<String>) -> Result<(), String> {
    let files = ql::kernel::files("driver")?;
    let texts = files.iter().map(|f| source(f)).collect::<Result<Vec<_>, String>>()?;
    let name = format!("driver.{:016x}.img", ql::kernel::native::host_key(&texts.concat())?);
    let image = format!("{}/target/qx-image/{name}", args[1]);
    if !std::path::Path::new(&image).exists() {
        ql::kernel::sys::set_args(&[args[0].clone(), args[1].clone(), "seed".into(), name]);
        let forms = files.iter().zip(&texts).map(|(f, t)| read(t.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
        let expansion = format!("((fn (expand) (expand (quote {}))) {})", write(&list(forms)), source(SURFACE)?);
        done(run_source(write(&run_source(expansion.as_bytes())?).as_bytes())?)?;
    }
    done(ql::kernel::native::run_file(&image, args)?)
}

fn done(v: Value) -> Result<(), String> { if let Value::Int(0) = v { Ok(()) } else { Err(text(&v)) } }
