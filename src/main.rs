//! The seed: it walks the QC program first.qc and what that one writes, which gives the four tools in qx-by/ that make everything else.
//! From then on this file only starts them: by.quench, the start program, runs driver.img, the qx driver.
mod kernel;
mod mem;
mod ops;
mod read;
mod sys;
mod walk;

use kernel::{outcome, read, run_source, source, write};
use std::{hash::{Hash, Hasher}, os::unix::process::CommandExt, path::Path, process::Command};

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
    if let Err(e) = started() {
        eprintln!("qx: {e}");
        std::process::exit(1);
    }
}

fn started() -> Result<(), String> {
    let (exe, root) = (std::env::current_exe().map_err(|e| e.to_string())?, root()?);
    let by = exe.with_file_name("qx-by");
    // Tools that go back to other rows of ops cannot print a program that uses a new one, so the seed makes them again.
    if std::fs::read_to_string(by.join("ops.qc")).ok().as_deref() != Some(ops::ROWS) {
        let (exe, root, by) = (exe.to_string_lossy().into_owned(), root.clone(), by.clone());
        let run = std::thread::Builder::new().stack_size(BIG_STACK).spawn(move || seeded(&exe, &root, &by)).map_err(|e| e.to_string())?;
        run.join().unwrap_or_else(|_| Err("the seed panicked".into()))?
    }
    Err(Command::new(by.join("by.quench")).arg(by.join("driver.img")).arg(exe).arg(root).args(std::env::args_os().skip(1)).exec().to_string())
}

/// Each step keeps what it made under a name that stands for the sources, so a run that was stopped goes on where it was.
fn seeded(exe: &str, root: &str, by: &Path) -> Result<(), String> {
    kernel::set_root(root);
    let made = by.with_file_name(format!("qx-by.seed.{:016x}", sources()?));
    std::fs::create_dir_all(&made).map_err(|e| e.to_string())?;
    let at = |name: &str| made.join(name).to_string_lossy().into_owned();
    let first = first()?;
    let walk = |program: &str, args: Vec<String>| { sys::set_args(args); done(run_source(program.as_bytes(), |w| outcome(w).unwrap_or_else(|e| e))?) };
    let step = |name: &str| walk(&first, vec!["first".into(), exe.into(), root.into(), name.into(), at("")]);
    let kept = |tool: &str, from: &str, to: &str| {
        if Path::new(&at(to)).exists() { return Ok(()) }
        let tmp = at(&format!("{to}.{}", std::process::id()));
        walk(&std::fs::read_to_string(at(tool)).map_err(|e| format!("{tool}: {e}"))?, vec!["by".into(), at(from), tmp.clone()])?;
        if Path::new(&format!("{tmp}.map")).exists() { std::fs::rename(format!("{tmp}.map"), at(&format!("{to}.map"))).map_err(|e| e.to_string())? }
        std::fs::rename(&tmp, at(to)).map_err(|e| e.to_string())
    };
    step("texts")?;
    for name in ["lower", "start", "names"] {
        let text = std::fs::read(at(&format!("{name}.src"))).map_err(|e| e.to_string())?;
        std::fs::write(at(&format!("{name}.qc")), expanded(&text_of(&text)?)?).map_err(|e| e.to_string())?;
    }
    step("asks")?;
    for name in ["lower", "start", "names"] { kept("names.walk", &format!("{name}.ask"), &format!("{name}.named"))? }
    step("inputs")?;
    for name in ["by", "start"] { kept("by.qc", &format!("{name}.in"), &format!("{name}.img"))? }
    step("tools")?;
    std::fs::write(at("ops.qc"), ops::ROWS).map_err(|e| e.to_string())?;
    let _ = std::fs::rename(by, by.with_file_name(format!("qx-by.old.{}", std::process::id())));
    std::fs::rename(&made, by).or_else(|e| if by.exists() { Ok(()) } else { Err(e.to_string()) })
}

/// A number that stands for every text the seed's tools are made of.
fn sources() -> Result<u64, String> {
    let mut files = vec!["qc/files.qc".to_string(), "qc/shapes.qc".into(), "qc/qx/first.qc".into(), SURFACE.into(), "qc/kernel/image.order".into()];
    files.extend(["layout", "shape", "heap", "os", "ops"].map(|n| format!("qc/kernel/{n}.qc")));
    for group in ["driver", "printer", "checker", "start"] { files.extend(kernel::files(group)?) }
    let mut h = std::hash::DefaultHasher::new();
    for f in &files { source(f)?.hash(&mut h) }
    Ok(h.finish())
}

/// The text of first.qc behind the driver's files.
fn first() -> Result<String, String> {
    let mut files = kernel::files("driver")?;
    files.push("qc/qx/first.qc".into());
    let texts = files.iter().map(|f| source(f)).collect::<Result<Vec<_>, String>>()?;
    once_named(&texts)?;
    let m = kernel::Mem::new();
    let forms = files.iter().zip(&texts).map(|(f, t)| read(&m, t.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
    expanded(&format!("({})", forms.into_iter().map(write).collect::<Vec<_>>().join(" ")))
}

fn text_of(src: &[u8]) -> Result<String, String> { let m = kernel::Mem::new(); Ok(read(&m, src)?.into_iter().map(write).collect()) }

/// The program the walked expander gives for FORMS.
fn expanded(forms: &str) -> Result<String, String> { run_source(format!("({} (quote {forms}))", source(SURFACE)?).as_bytes(), write) }

/// The driver gives every other program's units scopes of their own; nothing gives them to the driver while the seed walks it, so there a name stands once.
fn once_named(texts: &[String]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let mut names = texts.iter().flat_map(|t| t.lines()).filter_map(|l| l.strip_prefix("(define ")?.trim_start_matches('(').split([' ', ')']).next());
    names.try_for_each(|n| if seen.insert(n) { Ok(()) } else { Err(format!("the driver defines {n} twice")) })
}

fn done(said: String) -> Result<(), String> { if said == "0" { Ok(()) } else { Err(said) } }
