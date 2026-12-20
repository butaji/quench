//! `qx run FILE.qc|FILE.lua [args]`: a program from disk, run on the bytecode VM. Lua runs as
//! `quench-exp` runs it, under the Lua compiler built from `qc/lua-*.qc` now; QuenchCode prints
//! the value of its last form, if it has one.

use ql::lua::load::{run_script, set_arg};
use ql::value::Value;

use super::session::{Session, is_lua};

pub fn command(args: &[String]) -> Result<(), String> {
    let file = args.first().ok_or("usage: qx run FILE.qc|FILE.lua [args]")?;
    let result = if is_lua(file) { run_lua(args) } else { run_qc(file, args) };
    result.map(|mut s| s.vm.flush())
}

fn run_lua(args: &[String]) -> Result<Session, String> {
    let mut s = Session::with_disk_lua()?;
    run_script(&mut s.vm, args)?;
    Ok(s)
}

fn run_qc(file: &str, args: &[String]) -> Result<Session, String> {
    let src = std::fs::read(file).map_err(|e| format!("cannot open {file}: {e}"))?;
    let mut s = Session::new()?;
    // Compiled before `arg` is set: a compiler built from disk runs in the program's globals.
    let proto = s.compile_qc(&src, file)?;
    set_arg(&mut s.vm, args);
    // SAFETY: the prototype was compiled by this session's VM.
    let values = unsafe { ql::qc::boot::run_unchecked(&mut s.vm, proto) }?;
    if let Some(&v) = values.first().filter(|&&v| v != Value::NIL) {
        let text = s.show(v);
        s.vm.write(text.as_bytes());
        s.vm.write(b"\n");
    }
    Ok(s)
}
