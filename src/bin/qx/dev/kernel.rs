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
    let text = args.iter().map(|f| super::source::checked_text(f)).collect::<Result<Vec<_>, _>>()?;
    let term = super::lua_kernel::expand(&text.join("\n"))?;
    println!("{}", show(&ql::kernel::run_source(term.as_bytes())?));
    Ok(())
}

/// `qx kq-forms FILE`: the machine forms `qc/kernel/clif.qc` lowers the program to.
pub fn forms(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx kq-forms FILE".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", ql::kernel::native::lower(&src)?);
    Ok(())
}

/// `qx kq-image FILE OUT`: the program's machine-code image (what `quench` maps and runs, no compile).
pub fn image(args: &[String]) -> Result<(), String> {
    let [file, out] = args else {
        return Err("usage: qx kq-image FILE OUT".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    std::fs::write(out, ql::kernel::native::image(&src)?).map_err(|e| format!("{out}: {e}"))
}

/// `qx kq-native IMAGE ARGS...`: runs a machine-code image as the quench seed runs a program: IMAGE, then
/// ARGS, as `%sys-args`; the value is the output text, or (error . MESSAGE).
pub fn native(args: &[String]) -> Result<(), String> {
    let image = args.first().ok_or("usage: qx kq-native IMAGE [ARGS...]")?;
    let bytes = std::fs::read(image).map_err(|e| format!("{image}: {e}"))?;
    match ql::kernel::native::run_image(bytes, args.to_vec())? {
        Value::Pair(p) if matches!(&p.0, Value::Sym(s) if &**s == "error") => Err(ql::kernel::text(&p.1)),
        v => {
            print!("{}", ql::kernel::text(&v));
            Ok(())
        }
    }
}
