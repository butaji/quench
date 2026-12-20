//! `qx js [--check] FILE.js`: runs a script through the generated JS compiler (`qc/gen/js-compiler.qc`,
//! the second projection of `qc/js-interp.qc`), as `qx run` runs Lua through its generated compiler.

use ql::js;

pub fn command(args: &[String]) -> Result<(), String> {
    let (check, path) = match args {
        [p] => (false, p),
        [flag, p] if flag == "--check" => (true, p),
        _ => return Err("usage: qx js [--check] FILE.js".into()),
    };
    let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    if check {
        return js::parse(&mut ql::block::Blocks::default(), &src, path).map(drop);
    }
    js::run_script(path, &src)
}
