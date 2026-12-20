//! `qx kernel FILE`: runs a KQ program (`src/kernel`) and prints its final value.

pub fn command(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx kernel FILE".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let value = ql::kernel::run_source(&src)?;
    println!("{}", ql::kernel::show(&value));
    Ok(())
}
