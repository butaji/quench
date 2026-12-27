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

fn seed_thread() -> std::thread::Builder { std::thread::Builder::new().stack_size(256 << 20) }

const SURFACE: &str = "qc/kernel/surface.qc";

fn root() -> Result<String, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    here.ancestors().find(|d| d.join("qc/files.qc").is_file()).map(|d| d.to_string_lossy().into_owned())
        .ok_or_else(|| format!("no qc/files.qc at or above {}", here.display()))
}

fn main() { if let Err(e) = started() { eprintln!("qx: {e}"); std::process::exit(1); } }

fn started() -> Result<(), String> {
    let (exe, root) = (std::env::current_exe().map_err(|e| e.to_string())?, root()?);
    let by = exe.with_file_name("qx-by");
    kernel::set_root(&root);
    let (starter, host) = (by.join("by.quench"), format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH));
    let rows = source("qc/kernel/ops.qc")? + &source("qc/kernel/layout.qc")?;
    let tool = || { let mut c = Command::new(&starter); c.arg(by.join("driver.img")).arg(&exe).arg(&root); c };
    // Tools made for another machine can make nothing here: the seed makes this machine's own.
    let foreign = || read_head(&starter).is_none_or(|h| bin_target(&h).is_some_and(|t| t != host));
    let older = || foreign() || std::fs::read_to_string(by.join("rows.qc")).ok().as_deref() != Some(&rows);
    // The tools of the last language make the new ones; the seed makes them where there are none, or where the last ones can't.
    if older() && !foreign() { let _ = tool().arg("renew").status(); }
    if older() {
        if rows != [ops::ROWS, mem::LAYOUT].concat() { return Err("qc/kernel/ops.qc or layout.qc changed: run cargo build --release first".into()) }
        let (exe, root, by) = (exe.to_string_lossy().into_owned(), root.clone(), by.clone());
        let run = seed_thread().spawn(move || seeded(&exe, &root, &by)).map_err(|e| e.to_string())?;
        run.join().unwrap_or_else(|_| Err("the seed panicked".into()))?
    }
    if let Some(t) = read_head(&starter).and_then(|h| bin_target(&h)) && t != host {
        return Err(format!("{} is for {t}, host is {host} (remove stale {}* or check target backend)", starter.display(), by.display()));
    }
    Err(tool().args(std::env::args_os().skip(1)).exec().to_string())
}

fn read_head(path: &Path) -> Option<[u8; 20]> { let mut b = [0u8; 20]; std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut b).ok().map(|()| b) }

fn bin_target(b: &[u8; 20]) -> Option<&'static str> {
    if b.starts_with(b"\x7fELF") { Some(match u16::from_le_bytes([b[18], b[19]]) { 62 => "linux-x86_64", 183 => "linux-aarch64", _ => "unknown-elf" }) }
    else if b.starts_with(&[0xcf, 0xfa, 0xed, 0xfe]) { Some(match u32::from_le_bytes([b[4], b[5], b[6], b[7]]) { 0x0100_000c => "macos-aarch64", 0x0100_0007 => "macos-x86_64", _ => "unknown-macho" }) }
    else { None }
}

fn seeded(exe: &str, root: &str, by: &Path) -> Result<(), String> {
    eprintln!("qx: no tools here can make this tree's tools, so the seed makes them.");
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
    step("values")?;
    walk(&std::fs::read_to_string(at("values.qc")).map_err(|e| e.to_string())?, Vec::new())?;
    step("inputs")?;
    let lowerer = std::fs::read_to_string(at("by.qc")).map_err(|e| e.to_string())?;
    // Each walk has its own heap and thread-local arguments. Only the source is shared.
    let image = |name: &str, to: &str| walk(&lowerer, vec!["by".into(), at(&format!("{name}.in")), at(&format!("{to}.img"))]);
    let names: Vec<String> = (0..).map(|i| format!("part{i}")).take_while(|n| Path::new(&at(&format!("{n}.in"))).exists()).chain(["start".into()]).collect();
    // Keep one heap at a time when the address-space limit constrains the seed.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let walks = || { while let Some(n) = names.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { image(n, n)? } Ok::<(), String>(()) };
    let most = if mem::room() == mem::HEAP_RESERVE { std::thread::available_parallelism().map_or(1, |n| n.get()) } else { 1 };
    std::thread::scope(|scope| {
        let jobs = (0..most).map(|_| seed_thread().spawn_scoped(scope, walks).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
        jobs.into_iter().try_for_each(|job| job.join().map_err(|_| "a walk of the seed panicked")?)
    })?;
    image("joined", "by")?;
    step("tools")?;
    std::fs::write(at("rows.qc"), [ops::ROWS, mem::LAYOUT].concat()).map_err(|e| e.to_string())?;
    let _ = std::fs::rename(by, by.with_file_name(format!("qx-by.old.{}", std::process::id())));
    std::fs::rename(&made, by).or_else(|e| if by.exists() { Ok(()) } else { Err(e.to_string()) })
}

/// The text of first.qc behind the driver's files.
fn first() -> Result<String, String> {
    let mut files = kernel::files("driver")?;
    files.push("qc/qx/first.qc".into());
    let texts = files.iter().map(|f| source(f)).collect::<Result<Vec<_>, String>>()?;
    let m = kernel::Mem::new();
    let forms = files.iter().zip(&texts).map(|(f, t)| read(&m, t.as_bytes()).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, String>>()?.concat();
    expanded(&format!("({})", forms.into_iter().map(write).collect::<Vec<_>>().join(" ")))
}

fn text_of(src: &[u8]) -> Result<String, String> { let m = kernel::Mem::new(); Ok(read(&m, src)?.into_iter().map(write).collect()) }

/// The program the walked expander gives for FORMS.
fn expanded(forms: &str) -> Result<String, String> { run_source(format!("({} (quote {forms}))", source(SURFACE)?).as_bytes(), write) }

fn done(said: String) -> Result<(), String> { if said == "0" { Ok(()) } else { Err(said) } }
