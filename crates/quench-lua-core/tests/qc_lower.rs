//! The QuenchCode lowering (`dsl/lua-lower.qc`) builds the same term as the Rust lowering for
//! every case and benchmark it can lower; a program it does not handle falls back and is reported.

use std::path::Path;

use quench_core::pipeline::boot;
use quench_lua_core::lower::lower_program;
use quench_lua_core::qc_lower::lower_qc;
use quench_lua_syntax::parse_chunk;

fn lua_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "lua")).collect())
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn qc_lowering_matches_rust_lowering() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = lua_files(&root.join("tests/cases"));
    files.extend(lua_files(&root.join("../../quench-bench/lua/awfy")));
    let mut m = boot().expect("boot");
    let mut report = Vec::new();
    for path in files {
        let src = std::fs::read(&path).expect("read");
        let chunk = match parse_chunk(&src) {
            Ok(c) => c,
            Err(e) => {
                report.push(format!("{}: parse {e}", path.display()));
                continue;
            }
        };
        let name = path.to_string_lossy().into_owned();
        let rust = lower_program(&mut m.store, &chunk, &name, &[]).expect("rust lowering");
        m.pinned.push(rust);
        let qc = lower_qc(&mut m, &chunk, &name, &[]).expect("qc lowering");
        m.pinned.pop();
        match qc {
            None => report.push(format!("{}: fallback", path.display())),
            Some(qc) if qc == rust => report.push(format!("{}: same", path.display())),
            Some(qc) => report.push(format!("{}: DIFFERS (qc {} rust {})", path.display(), qc.0, rust.0)),
        }
    }
    println!("{}", report.join("\n"));
    let _ = std::fs::write("/tmp/wt23-qc-lower-report.txt", report.join("\n"));
    assert!(report.iter().all(|r| r.ends_with(": same") || r.ends_with(": fallback")), "mismatch");
}
