//! The JS edge of the kernel: a script's tree from the QC grammar (qc/kernel/syntax/js*.qc) as KQ quoted
//! data: a node a list of its items, a string (a tag, a name, a literal's text) (str BYTE...).

use super::lua_kernel::{compiled, expand, spec};

/// The KQ text of the JS source `src`, named `name` (a module when it ends in `.mjs`): its tree from the
/// QC grammar (`parse::tree`), or the grammar's error.
pub fn kq_tree(src: &[u8], name: &str) -> Result<String, String> {
    super::parse::tree("js", src, name)
}

/// The KQ term of the script whose tree is `tree` (`main_term` of its run).
pub fn kq_term(tree: &str) -> Result<String, String> {
    main_term(&format!("(js-run-p js-parser-fn (quote {tree}))"))
}

/// The KQ term of `main`, a surface program over the JS language: `lang.qc`, `js.qc`, then every
/// `qc/kernel/js-*.qc` (the JS sections and the builtins `js-lib.qc`) in name order, and `main`, expanded by
/// `surface.qc`, with the JS front end bound as `js-parser-fn` (eval and `Function` parse with it) and the same
/// grammar's pattern parser as `js-regex-parse` (RegExp): the
/// quench binary's JS entry is qc/qx/js-main.qc.
pub fn main_term(main: &str) -> Result<String, String> {
    let dir = super::root().join("qc/kernel");
    let mut parts: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("js-") && n.ends_with(".qc"))
        .collect();
    parts.sort();
    let mut text = spec(&["qc/kernel/js.qc"]);
    for p in parts {
        text.push('\n');
        text.push_str(compiled(&format!("qc/kernel/{p}")));
    }
    let run = expand(&format!("{text}\n{main}"))?;
    Ok(format!("((fn (front) ((fn (js-parser-fn js-regex-parse) {run}) (%car front) (%cdr front))) {})", super::parse::parser_term("js-front")?))
}

/// `qx jstree FILE.js`: prints the script's tree as KQ data.
pub fn command(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx jstree FILE.js".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    println!("{}", kq_tree(&src, file)?);
    Ok(())
}

/// `qx kq-js FILE.js`: runs the script as bytecode on the kernel and prints its output.
pub fn run(args: &[String]) -> Result<(), String> {
    let [file] = args else {
        return Err("usage: qx kq-js FILE.js".into());
    };
    let src = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let v = ql::kernel::run_source(kq_term(&kq_tree(&src, file)?)?.as_bytes())?;
    print!("{}", ql::kernel::show(&v));
    eprintln!("alloc {} words", ql::kernel::allocated_words());
    Ok(())
}
