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
    ("qc/lib/prims.qc", 506),
    ("qc/lib/args.qc", 207),
    ("qc/lib/math.qc", 571),
    ("qc/lib/base.qc", 523),
    ("qc/lib/table.qc", 343),
    ("qc/lib/string.qc", 334),
    ("qc/lib/sort.qc", 311),
    ("qc/algebras.qc", 953),
    ("qc/block.qc", 272),
    ("qc/budgets.qc", 35),
    ("qc/es-collections.qc", 5565),
    ("qc/es-date.qc", 2344),
    ("qc/es-intl.qc", 12660),
    ("qc/es-prim.qc", 2606),
    ("qc/es-promise.qc", 2294),
    ("qc/es-re.qc", 6056),
    ("qc/es-rt.qc", 25419),
    ("qc/es-temporal.qc", 23159),
    ("qc/es-typedarray.qc", 8938),
    ("qc/fold.qc", 515),
    ("qc/interp-core.qc", 329),
    ("qc/js-compile.qc", 3012),
    ("qc/js-fast-rt.qc", 2542),
    ("qc/js-interp.qc", 15333),
    ("qc/js-re.qc", 558),
    ("qc/js-scope.qc", 983),
    ("qc/lua-interp.qc", 2209),
    ("qc/mix-arity.qc", 1770),
    ("qc/mix-bta.qc", 3067),
    ("qc/mix-cells.qc", 241),
    ("qc/mix-fold.qc", 784),
    ("qc/mix-inline.qc", 862),
    ("qc/mix-memo.qc", 987),
    ("qc/mix-prelude.qc", 327),
    ("qc/mix-resolve.qc", 1602),
    ("qc/mix-spec.qc", 1818),
    ("qc/mix-values.qc", 320),
    ("qc/ops-view.qc", 620),
    ("qc/qc-emit.qc", 5364),
    ("qc/qc-interp.qc", 1107),
    ("qc/src-view.qc", 523),
    ("qc/state.qc", 323),
    ("qc/unfold-prims.qc", 1490),
    ("qc/gen/lua-compiler.qc", 16828),
    ("qc/gen/qc-compiler.qc", 12730),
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

/// The frozen ceiling of the source `name`, if it has one.
fn ceiling(name: &str) -> Option<usize> {
    CEILINGS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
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
    let mut over = Vec::new();
    for (path, text) in &sources {
        let n = compiled(text, path).unwrap_or_else(|e| panic!("{path}: {e}"));
        if ceiling(path).is_some_and(|c| n > c) {
            over.push(format!("{path} {n} > {}", ceiling(path).unwrap()));
        }
    }
    for name in stems(AWFY_DIR) {
        let n = awfy_instructions(&name).unwrap_or_else(|e| panic!("awfy/{name}: {e}"));
        let key = format!("awfy/{name}");
        if ceiling(&key).is_some_and(|c| n > c) {
            over.push(format!("{key} {n} > {}", ceiling(&key).unwrap()));
        }
    }
    eprintln!("qc sources: {}, ceilings: {}", sources.len(), CEILINGS.len());
    assert!(over.is_empty(), "instructions over the frozen ceilings: {}", over.join("; "));
}

}
