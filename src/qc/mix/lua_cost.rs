//! The Jones law of the Lua compiler's cost: the generated Lua compiler (qc/gen/lua-compiler.qc, the
//! second projection of lua-interp, cogen's output) compiles each AWFY program at no more work than
//! the hand-written compiler (lua.qc, deleted) did. Cost is the VM's work (`Vm::work`) from the
//! source tree to the prototype: the frames the compile pushes (one per call) plus the heap objects
//! it allocates. The count is exact and deterministic, so a ratio is the same on every run and
//! machine; no clock is read.

use super::*;
use crate::laws;

/// The AWFY programs.
pub const AWFY_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
/// The committed generated Lua compiler.
pub const LUA_COMPILER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/gen/lua-compiler.qc");
/// lua.qc's compile work per AWFY program (`Vm::work`, as `generated_work` measures the generated
/// compiler), frozen when lua.qc was deleted. Ceilings: shrink-only, never widened.
pub const HAND_WORK: &[(&str, u64)] = &[
    ("bounce", 1568),
    ("cd", 3394),
    ("deltablue", 3154),
    ("havlak", 2778),
    ("json", 2733),
    ("list", 270),
    ("mandelbrot", 369),
    ("nbody", 749),
    ("permute", 221),
    ("queens", 305),
    ("richards", 1094),
    ("sieve", 205),
    ("storage", 1485),
    ("towers", 283),
];

/// The frozen compile work of lua.qc on `name`.
pub fn hand_work(name: &str) -> u64 {
    HAND_WORK.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no frozen lua.qc work for {name}")).1
}

/// lua-interp with the core it shares with qc-interp.
pub static LUA_INTERP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| sources(super::project::LUA_INTERP.source).unwrap());

/// A VM with mix, lua-interp and Lua's library, `arg` = {"1", inner, "1"} as AWFY reads it.
pub fn lua_vm(inner: &[u8]) -> Vm {
    let (mut vm, _) = vm_with_mix().unwrap();
    crate::lib::open_all(&mut vm);
    crate::lua::load::install(&mut vm).unwrap();
    load_source(&mut vm, &LUA_INTERP, "lua-interp").unwrap();
    let arg = vm.table();
    for (i, a) in [b"1".as_slice(), inner, b"1"].into_iter().enumerate() {
        let a = vm.string(a);
        vm.set(arg, Value::int(i as i64 + 1), a).expect("an integer key");
    }
    vm.set_global("arg", arg);
    vm
}

/// The generated Lua compiler's prototype as an image, compiled once per process from its text:
/// each VM loads the image instead of compiling the text again.
static COMPILER_IMAGE: std::sync::OnceLock<Result<Vec<u8>, String>> = std::sync::OnceLock::new();

fn compiler_image(blocks: &str) -> Result<&'static [u8], String> {
    COMPILER_IMAGE.get_or_init(|| build_compiler_image(blocks)).as_ref().map(Vec::as_slice).map_err(Clone::clone)
}

fn build_compiler_image(blocks: &str) -> Result<Vec<u8>, String> {
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, r| {
        let program = data(vm, blocks)?;
        let program = r.push(vm, program);
        let proto = compile_residual(vm, program, "luac")?;
        Ok(vm.with_blocks(|vm, b| crate::qc::image::write(vm, b, &proto)))
    })
}

/// The generated Lua compiler (`blocks`, its text) as a function of `vm`, rooted in `r`.
pub fn compiler_fn(vm: &mut Vm, r: &mut Roots, blocks: &str) -> Result<Value, String> {
    let bytes = compiler_image(blocks)?;
    let proto = vm.with_blocks(|vm, b| crate::qc::image::read(vm, b, bytes))?;
    let f = boot::run(vm, proto)?[0];
    Ok(r.push(vm, f))
}

/// The programs of `dir`, by file stem, sorted.
pub fn stems(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The work `f` does on `vm`: the difference of its work count across the call.
fn work(vm: &mut Vm, mut f: impl FnMut(&mut Vm)) -> u64 {
    let before = vm.work();
    f(vm);
    vm.work() - before
}

/// One AWFY program's compile work, source tree to prototype: the generated compiler's residual
/// (`project::generate`) then that compiled by the bootstrap (`boot::residual`), natively
/// compiled. Each is one run on its own fresh VM, so the count does not depend on what ran before.
fn generated_work(name: &str) -> u64 {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, roots| {
        let chunk = crate::lua::load::source(vm, &src, name).unwrap();
        let chunk = roots.push(vm, chunk);
        let f = crate::lua::load::generator(vm);
        work(vm, |vm| {
            let mark = vm.blocks.mark();
            let residual = project::generate(vm, roots, f, chunk, "lua").unwrap_or_else(|e| panic!("{e}"));
            _ = boot::residual(vm, residual, name).unwrap_or_else(|e| panic!("{e}"));
            vm.blocks.truncate(mark);
        })
    })
}

laws! {

/// The generated Lua compiler's work on each AWFY program is at most lua.qc's (`HAND_WORK`): the
/// ratio generated / hand is at most 1 on every program. It is not yet: the law fails, and prints
/// every ratio, until the generated compiler is at least as cheap as the hand one was.
#[law]
fn generated_lua_compiler_costs_at_most_hand() {
    // QL_AWFY names one program, to measure it alone (callgrind).
    let only = std::env::var("QL_AWFY").ok();
    // The first compile in a process writes the images beside the executable and memoizes the
    // generating extension, so it would count work the rest do not: warm up on one program
    // (not measured), and every measured compile sees the same caches whatever the disk holds.
    if let Some(first) = stems(AWFY_DIR).first() {
        _ = generated_work(first);
    }
    let rows: Vec<(String, u64, u64)> = stems(AWFY_DIR)
        .into_iter()
        .filter(|n| only.as_ref().is_none_or(|o| o == n))
        .map(|n| {
            let g = generated_work(&n);
            let h = hand_work(&n);
            (n, g, h)
        })
        .collect();
    let worst = rows.iter().map(|(_, g, h)| *g as f64 / *h as f64).fold(0.0, f64::max);
    let lines: Vec<String> = rows.iter().map(|(n, g, h)| format!("{n} {:.4} (generated {g}, lua.qc {h})", *g as f64 / *h as f64)).collect();
    eprintln!("generated / lua.qc compile work: worst {worst:.4} (law: at most 1)\n{}", lines.join("\n"));
    let over: Vec<&str> = rows.iter().filter(|(_, g, h)| g > h).map(|(n, _, _)| n.as_str()).collect();
    assert!(over.is_empty(), "the generated Lua compiler costs more than lua.qc on: {}", over.join(" "));
}

}
