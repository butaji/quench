use ql::kernel::{Mem, outcome, read, run_source, show, source, write};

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

/// qx runs its driver as an image named by the driver's text, the operations of the binary and the binary itself. A new binary's image is built by an image of the same driver text; only a new driver text is walked once, and the walked driver checks and builds its image.
fn drive(args: Vec<String>) -> Result<(), String> {
    let files = ql::kernel::files("driver")?;
    let texts = files.iter().map(|f| source(f)).collect::<Result<Vec<_>, String>>()?;
    let same = format!("driver.{:016x}.", std::hash::BuildHasher::hash_one(&ql::kernel::Fixed::default(), (&texts, ql::kernel::native::OPS_FINGERPRINT)));
    let (dir, name) = (format!("{}/target/qx-image", args[1]), format!("{same}{:016x}.img", std::hash::BuildHasher::hash_one(&ql::kernel::Fixed::default(), std::fs::metadata(&args[0]).and_then(|m| m.modified()).ok())));
    let image = format!("{dir}/{name}");
    if !std::path::Path::new(&image).exists() {
        let seed = vec![args[0].clone(), args[1].clone(), "seed".into(), name];
        match std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.starts_with(&same) && n.ends_with(".img")) {
            Some(older) => done(ql::kernel::native::run_file(&format!("{dir}/{older}"), seed, outcome)?)?,
            None => {
                once_named(&texts)?;
                ql::kernel::sys::set_args(seed);
                let m = Mem::new();
                let forms = files.iter().zip(&texts).map(|(f, t)| read(&m, t.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
                let expansion = format!("((fn (expand) (expand (quote ({})))) {})", forms.into_iter().map(write).collect::<Vec<_>>().join(" "), source(SURFACE)?);
                done(run_source(run_source(expansion.as_bytes(), write)?.as_bytes(), show)?)?
            }
        }
    }
    done(ql::kernel::native::run_file(&image, args, outcome)?)
}

/// The driver gives every other program's units scopes of their own; nothing gives them to the driver while the seed walks it, so there a name stands once.
fn once_named(texts: &[String]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let names = texts.iter().flat_map(|t| t.lines()).filter_map(|l| l.strip_prefix("(define ")?.trim_start_matches('(').split([' ', ')']).next());
    names.fold(Ok(()), |ok, n| if seen.insert(n) { ok } else { Err(format!("the driver defines {n} twice")) })
}

fn done(said: String) -> Result<(), String> { if said == "0" { Ok(()) } else { Err(said) } }
