//! `qx kernel FILE` runs a KQ program on the CEK machine, `qx kq-run FILE` as bytecode (`src/kernel`);
//! each prints the program's final value.

use ql::kernel::{Value, show};

pub fn command(name: &str, args: &[String], eval: fn(&[u8]) -> Result<Value, String>) -> Result<(), String> {
    let [file] = args else {
        return Err(format!("usage: qx {name} FILE"));
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", show(&eval(&src)?));
    Ok(())
}
