//! `qx qc FILE [ARGS...]`: a surface-QC program (a file, or a folder of .qc files) on the kernel, as bytecode: `surface.qc` expands it, and
//! it runs with this executable's path, then ARGS, as `%sys-args`. Its value is printed unless it is 0;
//! any other value is a failure. `qx check [WORD...]` is `qx qc qc/qx/check/` from the crate root:
//! every check, written in QC (corpora, tiers, jobs and verdicts are all QC's).

use super::lua_kernel::expand;

const CHECK: &str = "qc/qx/check/";
const BUILD: &str = "qc/qx/build.qc";

pub fn run(file: &str, args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut all = vec![exe.to_string_lossy().into_owned()];
    all.extend_from_slice(args);
    ql::kernel::sys::set_args(&all);
    let src = program_text(file)?;
    match ql::kernel::run_source(expand(&src)?.as_bytes())? {
        ql::kernel::Value::Int(0) => Ok(()),
        v => Err(ql::kernel::show(&v)),
    }
}

/// The program in `path`: the file, or a folder's .qc files one after another in name order.
fn program_text(path: &str) -> Result<String, String> {
    let Ok(dir) = std::fs::read_dir(path) else { return super::source::checked_text(path) };
    let mut files: Vec<_> = dir.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    files.sort();
    files.iter().map(|f| super::source::checked_text(&f.to_string_lossy())).collect::<Result<Vec<_>, _>>().map(|t| t.join("\n"))
}

pub fn qc(args: &[String]) -> Result<(), String> {
    let [file, rest @ ..] = args else { return Err("usage: qx qc FILE [ARGS...]".into()) };
    run(file, rest)
}

pub fn command(args: &[String]) -> Result<(), String> {
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).map_err(|e| e.to_string())?;
    run(CHECK, args)
}

/// `qx build [OUT]`: `qx qc qc/qx/build.qc` from the crate root.
pub fn build(args: &[String]) -> Result<(), String> {
    let start = std::time::Instant::now();
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).map_err(|e| e.to_string())?;
    run(BUILD, args)?;
    eprintln!("built in {} ms", start.elapsed().as_millis());
    Ok(())
}
