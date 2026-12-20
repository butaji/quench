//! `qx run FILE.qc|FILE.lua [args]`: a program from disk, run on the bytecode VM. Lua runs as
//! `quench-exp` runs it, under the Lua compiler built from `qc/lua-*.qc` now; QuenchCode prints
//! the value of its last form, if it has one.

use super::session::{Session, is_lua};

pub fn command(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or("usage: qx run FILE.qc|FILE.lua [args]")?;
    let result = if is_lua(file) { run_lua(args) } else { run_qc(args) };
    result.map(|mut s| s.vm.flush())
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
