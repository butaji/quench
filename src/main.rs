//! The seed: it walks the QC program first.qc and what that one writes, which gives the four tools in qx-by/ that make everything else.
//! From then on this file only starts them: by.quench, the start program, runs driver.img, the qx driver.
mod kernel;
mod mem;
mod ops;
mod read;
mod sys;
mod walk;

use kernel::{outcome, read, run_source, source, write};
use std::{os::unix::process::CommandExt, path::Path, process::Command};

const BIG_STACK: usize = 256 << 20;

const SURFACE: &str = "qc/kernel/surface.qc";

fn root() -> Result<String, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    here.ancestors().find(|d| d.join("qc/files.qc").is_file()).map(|d| d.to_string_lossy().into_owned())
        .ok_or_else(|| format!("no qc/files.qc at or above {}", here.display()))
}

fn main() { if let Err(e) = started() { eprintln!("qx: {e}"); std::process::exit(1); } }

fn started() -> Result<(), String> {
    let (exe, root) = (std::env::current_exe().map_err(|e| e.to_string())?, root()?);
    let (by, host) = (exe.with_file_name("qx-by"), format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH));
    let starter = by.join("by.quench");
    // Tools that go back to other rows of ops cannot print a program that uses a new one, so the seed makes them again.
    if std::fs::read_to_string(by.join("rows.qc")).ok().as_deref() != Some(ops::ROWS) || read_head(&starter).is_none_or(|h| bin_target(&h).is_some_and(|t| t != host)) {
        let (exe, root, by) = (exe.to_string_lossy().into_owned(), root.clone(), by.clone());
        let run = std::thread::Builder::new().stack_size(BIG_STACK).spawn(move || seeded(&exe, &root, &by)).map_err(|e| e.to_string())?;
        run.join().unwrap_or_else(|_| Err("the seed panicked".into()))?
    }
    if let Some(t) = read_head(&starter).and_then(|h| bin_target(&h)) && t != host {
        return Err(format!("{} is for {t}, host is {host} (remove stale {}* or check target backend)", starter.display(), by.display()));
    }
    let e = Command::new(&starter).arg(by.join("driver.img")).arg(exe).arg(root).args(std::env::args_os().skip(1)).exec();
    Err(format!("cannot exec {}: {e} (if stale, remove {}* and retry)", starter.display(), by.display()))
}

fn read_head(path: &Path) -> Option<[u8; 20]> { let mut b = [0u8; 20]; std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut b).ok().map(|()| b) }

fn bin_target(b: &[u8; 20]) -> Option<&'static str> {
    if b.starts_with(b"\x7fELF") { Some(match u16::from_le_bytes([b[18], b[19]]) { 62 => "linux-x86_64", 183 => "linux-aarch64", _ => "unknown-elf" }) }
    else if b.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) { Some(match u32::from_le_bytes([b[4], b[5], b[6], b[7]]) { 0x0100_000c => "macos-aarch64", 0x0100_0007 => "macos-x86_64", _ => "unknown-macho" }) }
    else { None }
}

fn seeded(exe: &str, root: &str, by: &Path) -> Result<(), String> {
    eprintln!("qx: this tree's tools are older than its language and operations, so the seed makes them again. This takes about a minute and a half and happens only once.");
    kernel::set_root(root);
    let made = by.with_file_name(format!("qx-by.seed.{}", std::process::id()));
    std::fs::create_dir_all(&made).map_err(|e| e.to_string())?;
    let at = |name: &str| made.join(name).to_string_lossy().into_owned();
    let first = first()?;
    let walk = |program: &str, args: Vec<String>| { sys::set_args(args); done(run_source(program.as_bytes(), |w| outcome(w).unwrap_or_else(|e| e))?) };
    let step = |name: &str| walk(&first, vec!["first".into(), exe.into(), root.into(), name.into(), at("")]);
    step("texts")?;
    for (from, to) in [("lower.src", "lower.qc"), ("start.src", "start.qc")] {
        let text = std::fs::read(at(from)).map_err(|e| e.to_string())?;
        std::fs::write(at(to), expanded(&text_of(&text)?)?).map_err(|e| e.to_string())?;
    }
    step("inputs")?;
    let lowerer = std::fs::read_to_string(at("by.qc")).map_err(|e| e.to_string())?;
    walk(&lowerer, vec!["by".into(), at("by.in"), at("by.img")])?;
    walk(&lowerer, vec!["by".into(), at("start.in"), at("start.img")])?;
    step("tools")?;
    std::fs::write(at("rows.qc"), ops::ROWS).map_err(|e| e.to_string())?;
    let _ = std::fs::rename(by, by.with_file_name(format!("qx-by.old.{}", std::process::id())));
    std::fs::rename(&made, by).or_else(|e| if by.exists() { Ok(()) } else { Err(e.to_string()) })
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
