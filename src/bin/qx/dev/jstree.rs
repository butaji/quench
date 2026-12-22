//! The JS edge of the new core: a script's tree from the JS front end (`ql::js::parse`) as KQ quoted
//! data: a node a list of its items, a string (a tag, a name, a literal's text) (str BYTE...).

use ql::block::read::Atom;
use ql::block::{Blocks, Ref};

use super::lua_kernel::{compiled, expand, spec};

/// Appends the KQ text of `r` to `out`.
fn put(b: &Blocks, r: Ref, out: &mut String) {
    match b.atom(r) {
        Atom::Node(_) => {
            out.push('(');
            for (i, &x) in b.list(r).unwrap_or_default().iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                put(b, x, out);
            }
            out.push(')');
        }
        Atom::Str(s) => out.push_str(&format!("(str{})", s.iter().map(|c| format!(" {c}")).collect::<String>())),
        Atom::Int(i) => out.push_str(&i.to_string()),
        Atom::Float(f) => out.push_str(&format!("{f:?}")),
        Atom::Sym(s) => out.push_str(&String::from_utf8_lossy(s)),
        Atom::Bool(t) => out.push_str(if t { "#t" } else { "#f" }),
        Atom::Nil => out.push_str("()"),
    }
}

/// The KQ text of the JS script `src`, named `name`: its tree, or the front end's error.
pub fn kq_tree(src: &[u8], name: &str) -> Result<String, String> {
    kq_tree_mode(src, name, false)
}

/// The KQ text of the JS source `src`, a module when `module`.
pub fn kq_tree_mode(src: &[u8], name: &str, module: bool) -> Result<String, String> {
    let text = std::str::from_utf8(src).map_err(|e| format!("{name}: {e}"))?;
    let mut b = Blocks::default();
    let root = ql::js::parse_with_mode(&mut b, text, name, module)?;
    let mut out = String::new();
    put(&b, root, &mut out);
    Ok(out)
}

/// The KQ term of the script whose tree is `tree`: `lang.qc`, `js.qc`, then every `qc/kernel/js-*.qc` but the
/// grammar's (the JS sections and the builtins `js-lib.qc`) in name order, and the run, expanded by `surface.qc`.
pub fn kq_term(tree: &str) -> Result<String, String> {
    let dir = super::root().join("qc/kernel");
    let mut parts: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("js-") && n.ends_with(".qc"))
        .filter(|n| !super::parse::LANGS.iter().any(|(_, files, _)| files.iter().any(|f| f.ends_with(&format!("/{n}")))))
        .collect();
    parts.sort();
    let mut text = spec(&["qc/kernel/js.qc"]);
    for p in parts {
        text.push('\n');
        text.push_str(compiled(&format!("qc/kernel/{p}")));
    }
    expand(&format!("{text}\n(js-run (quote {tree}))"))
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
    let v = ql::kernel::run_bc_source(kq_term(&kq_tree(&src, file)?)?.as_bytes())?;
    print!("{}", ql::kernel::show(&v));
    Ok(())
}
