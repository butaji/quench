//! The QuenchCode compiler (qc/qc-emit.qc, natively compiled into the binary) is the only compiler
//! of QuenchCode. Every QuenchCode source of the tree compiles through it, and each stays within
//! the instruction count frozen when the Rust compiler it replaced was deleted: a ceiling, shrink-only,
//! never widened (a source that gets bigger is a regression to answer, not a ceiling to raise).

use crate::laws;
use crate::proto::Proto;
use crate::qc::boot;
use crate::qc::mix::lua_cost::{AWFY_DIR, lua_vm, stems};
use crate::qc::mix::project;
use crate::qc::native::STDLIB_FILES;
use crate::qc::primitives;
use crate::vm::Vm;

/// The instructions of `p`, its nested prototypes included.
fn instructions(p: &Proto) -> usize {
    p.code.len() + p.protos.iter().map(|q| instructions(q)).sum::<usize>()
}

/// The instruction count of each source, frozen at the Rust compiler's output for it
/// (qc/ and qc/gen/ files, the standard library, and the Lua compiler's residual of each AWFY
/// program, `awfy/NAME`), captured before that compiler was deleted.
pub const CEILINGS: &[(&str, usize)] = &[
    ("lib/prims", 506),
    ("lib/args", 207),
    ("lib/math", 571),
    ("lib/base", 523),
    ("lib/table", 343),
    ("lib/string", 334),
    ("lib/sort", 311),
    ("algebras", 953),
    ("block", 272),
    ("budgets", 35),
    ("es-collections", 5565),
    ("es-date", 2344),
    ("es-intl", 12660),
    ("es-prim", 2606),
    ("es-promise", 2294),
    ("es-re", 6056),
    ("es-rt", 25419),
    ("es-temporal", 23159),
    ("es-typedarray", 8938),
    ("fold", 515),
    ("interp-core", 329),
    ("js-compile", 3012),
    ("js-fast-rt", 2542),
    ("js-interp", 15333),
    ("js-re", 558),
    ("js-scope", 983),
    ("lua-interp", 2209),
    ("mix-arity", 1770),
    ("mix-bta", 3067),
    ("mix-cells", 241),
    ("mix-fold", 784),
    ("mix-inline", 862),
    ("mix-memo", 987),
    ("mix-prelude", 327),
    ("mix-resolve", 1602),
    ("mix-spec", 1818),
    ("mix-values", 320),
    ("ops-view", 620),
    ("qc-emit", 5364),
    ("qc-interp", 1107),
    ("src-view", 523),
    ("state", 323),
    ("unfold-prims", 1490),
    ("gen/lua-compiler", 16828),
    ("gen/qc-compiler", 12730),
    ("awfy/bounce", 1232),
    ("awfy/cd", 2765),
    ("awfy/deltablue", 2531),
    ("awfy/havlak", 2300),
    ("awfy/json", 2323),
    ("awfy/list", 220),
    ("awfy/mandelbrot", 310),
    ("awfy/nbody", 495),
    ("awfy/permute", 176),
    ("awfy/queens", 231),
    ("awfy/richards", 1014),
    ("awfy/sieve", 153),
    ("awfy/storage", 1157),
    ("awfy/towers", 224),
];

/// Source IDs are relative to qc/ without the extension, or awfy/NAME.
fn source_id(path: &str) -> &str {
    path.strip_prefix("qc/").and_then(|s| s.strip_suffix(".qc")).unwrap_or(path)
}

/// The QuenchCode `text`, compiled by the QuenchCode compiler: its instruction count.
fn compiled(text: &str, name: &str) -> Result<usize, String> {
    let mut vm = Vm::new();
    primitives::register(&mut vm);
    vm.adopt_syms();
    let p = boot::bootstrap(&mut vm, text.as_bytes(), name)?;
    Ok(instructions(&p))
}

/// The QuenchCode sources of `dir` (not its subdirectories), by path relative to the crate root.
fn sources_of(dir: &str) -> Vec<(String, String)> {
    let mut paths: Vec<_> = std::fs::read_dir(format!("{}/{dir}", env!("CARGO_MANIFEST_DIR"))).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "qc")).collect();
    paths.sort();
    paths.iter().map(|p| (format!("{dir}/{}", p.file_name().unwrap().to_string_lossy()), std::fs::read_to_string(p).unwrap())).collect()
}

/// The Lua compiler's residual of the AWFY program `name`, compiled by the QuenchCode compiler.
fn awfy_instructions(name: &str) -> Result<usize, String> {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).map_err(|e| e.to_string())?;
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, roots| -> Result<usize, String> {
        let chunk = crate::lua::load::source(vm, &src, name)?;
        let chunk = roots.push(vm, chunk);
        let f = crate::lua::load::generator(vm);
        let residual = project::generate(vm, roots, f, chunk, "lua")?;
        let residual = roots.push(vm, residual);
        let mark = vm.blocks.mark();
        let p = boot::residual(vm, residual, name);
        vm.blocks.truncate(mark);
        p.map(|p| instructions(&p))
    })
}

laws! {

/// Every QuenchCode source compiles, and no source's prototype has more instructions than its
/// frozen ceiling (`CEILINGS`): the standard library, qc/ and qc/gen/, the two sources of src/qc,
/// and the Lua compiler's residual of each AWFY program.
#[law]
fn emit_within_frozen_ceilings() {
    let mut sources = Vec::new();
    for (path, text) in STDLIB_FILES {
        sources.push((path.to_string(), text.to_string()));
    }
    sources.extend(sources_of("qc"));
    sources.extend(sources_of("qc/gen"));
    for path in ["src/qc/forms.qc", "src/qc/values.qc"] {
        sources.push((path.to_string(), std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()));
    }
    let mut remaining: std::collections::BTreeMap<_, _> = CEILINGS.iter().copied().collect();
    assert_eq!(remaining.len(), CEILINGS.len(), "duplicate instruction budget");
    let mut over = Vec::new();
    let mut check = |path: &str, n: usize| {
        if let Some(limit) = remaining.remove(source_id(path)) && n > limit {
            over.push(format!("{path} {n} > {limit}"));
        }
    };
    for (path, text) in &sources {
        check(path, compiled(text, path).unwrap_or_else(|e| panic!("{path}: {e}")));
    }
    for name in stems(AWFY_DIR) {
        let key = format!("awfy/{name}");
        check(&key, awfy_instructions(&name).unwrap_or_else(|e| panic!("{key}: {e}")));
    }
    assert!(remaining.is_empty(), "missing budgeted sources: {remaining:?}");
    eprintln!("qc sources: {}, ceilings: {}", sources.len(), CEILINGS.len());
    assert!(over.is_empty(), "instructions over the frozen ceilings: {}", over.join("; "));
}

}
