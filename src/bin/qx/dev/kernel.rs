//! `qx kernel FILE` runs a KQ program on the CEK machine, `qx kq-run FILE` as bytecode (`src/kernel`);
//! each prints the program's final value. `qx kq-surf FILE...` expands the surface QC files, read as one
//! program in order (a library's files, then a test), and runs it as bytecode.

use ql::kernel::{Value, show};

pub fn command(name: &str, args: &[String], eval: fn(&[u8]) -> Result<Value, String>) -> Result<(), String> {
    let [file] = args else {
        return Err(format!("usage: qx {name} FILE"));
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", show(&eval(&src)?));
    Ok(())
}

pub fn surface(args: &[String]) -> Result<(), String> {
    let text = args.iter().map(|f| std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))).collect::<Result<Vec<_>, _>>()?;
    let term = super::lua_kernel::expand(&text.join("\n"))?;
    println!("{}", show(&ql::kernel::run_bc_source(term.as_bytes())?));
    Ok(())
}
