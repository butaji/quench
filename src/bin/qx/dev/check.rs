//! `qx qc FILE [ARGS...]`: a surface-QC program on the kernel, as bytecode: `surface.qc` expands it, and
//! it runs with this executable's path, then ARGS, as `%sys-args`. Its value is printed unless it is 0;
//! any other value is a failure. `qx check [WORD...]` is `qx qc qc/qx/check.qc` from the crate root:
//! every check, written in QC (corpora, tiers, jobs and verdicts are all QC's).

use super::lua_kernel::expand;

const CHECK: &str = "qc/qx/check.qc";
const BUILD: &str = "qc/qx/build.qc";

pub fn run(file: &str, args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut all = vec![exe.to_string_lossy().into_owned()];
    all.extend_from_slice(args);
    ql::kernel::sys::set_args(&all);
    let src = super::source::checked_text(file)?;
    match ql::kernel::run_bc_source(expand(&src)?.as_bytes())? {
        ql::kernel::Value::Int(0) => Ok(()),
        v => Err(ql::kernel::show(&v)),
    }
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
