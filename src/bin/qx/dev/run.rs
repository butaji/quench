//! `qx run [--clif | --clif-image] FILE.qc|FILE.lua [args]`: a program from disk, run on the bytecode
//! VM. Lua runs as `quench-exp` runs it, under the Lua compiler built from `qc/lua-*.qc` now;
//! QuenchCode prints the value of its last form, if it has one.
//!
//! The handler flags are dev modes: `--clif` first compiles the op Blocks in `qc/ops/*.qc` with
//! Cranelift, in memory, and runs on those handlers; `--clif-image` emits them as a code image,
//! maps it and adopts it. They read `qc/` from disk, so they live here and not in the product.

use super::session::{Session, is_lua};

/// Which handlers the run uses: the binary's own, or Cranelift's compiled from `qc/ops` now.
#[derive(Clone, Copy, PartialEq)]
enum Handlers {
    Own,
    Clif,
    ClifImage,
}

pub fn command(args: &[String]) -> Result<(), String> {
    let (handlers, args) = split_flag(args);
    install(handlers)?;
    let file = args.first().ok_or("usage: qx run [--clif | --clif-image] FILE.qc|FILE.lua [args]")?;
    let result = if is_lua(file) { run_lua(args) } else { run_qc(args) };
    result.map(|mut s| s.vm.flush())
}

/// The handler flag before the file, and the arguments from the file on.
fn split_flag(args: &[String]) -> (Handlers, &[String]) {
    match args.first().map(String::as_str) {
        Some("--clif") => (Handlers::Clif, &args[1..]),
        Some("--clif-image") => (Handlers::ClifImage, &args[1..]),
        _ => (Handlers::Own, args),
    }
}

#[cfg(feature = "clif")]
fn install(handlers: Handlers) -> Result<(), String> {
    use ql::vm::clif;
    let start = std::time::Instant::now();
    let done = match handlers {
        Handlers::Own => return Ok(()),
        Handlers::Clif => format!("clif: {} handlers compiled", clif::install(&ql::qc::algebra::handler_sources()?)?),
        Handlers::ClifImage => {
            let base = ql::image::layout::QCODE_BASE;
            let code = clif::emit(&ql::qc::algebra::handler_sources()?, base)?;
            ql::clif::map_image(base, &code)?;
            // SAFETY: the image was emitted for `base` and is mapped there.
            let n = unsafe { clif::adopt(base, false)? };
            format!("clif image: {n} ops, {} bytes, emitted and adopted", code.len())
        }
    };
    if std::env::var_os("QX_TIMING").is_some() {
        eprintln!("{done} in {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    }
    Ok(())
}

#[cfg(not(feature = "clif"))]
fn install(handlers: Handlers) -> Result<(), String> {
    match handlers {
        Handlers::Own => Ok(()),
        _ => Err("the --clif handler flags need feature `clif`".into()),
    }
}

fn run_lua(args: &[String]) -> Result<Session, String> {
    let mut s = Session::with_disk_lua()?;
    ql::lua::load::run_script(&mut s.vm, args)?;
    Ok(s)
}

fn run_qc(args: &[String]) -> Result<Session, String> {
    let mut s = Session::new()?;
    let bytes: Vec<&[u8]> = args.iter().map(|s| s.as_bytes()).collect();
    s.run_qc_script(&bytes)?;
    Ok(s)
}
