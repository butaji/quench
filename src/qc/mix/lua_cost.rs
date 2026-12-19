//! The cost law of the second projection: the Lua compiler cogen makes of lua-interp
//! (qc/gen/lua-compiler.qc) compiles each AWFY program at no more cost than the hand-written one
//! (lua.qc), so the generated compiler is the cheapest. Both run natively compiled, and each is
//! measured from the source tree to the prototype. Cost is the VM's work (`Vm::work`): the frames
//! the compile pushes (one per call) plus the heap objects it allocates. The count is exact and
//! deterministic, so a ratio is the same on every run and machine; no clock is read.

use super::*;
use crate::laws;

/// The AWFY programs.
pub const AWFY_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
/// The committed generated Lua compiler.
pub const LUA_COMPILER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/gen/lua-compiler.qc");
/// The law is cost(generated) <= cost(lua.qc) on every program. Until it holds, it holds with this
/// factor (the worst ratio measured when it was last lowered), so no change makes the generated
/// compiler dearer; lower it as the compiler gets cheaper, to 1.
const EXPECTED_RATIO: f64 = 7.46;

/// lua-interp with the core it shares with qc-interp.
pub static LUA_INTERP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| sources(super::project::LUA_INTERP.source).unwrap());

/// A VM with mix, lua-interp and Lua's library, `arg` = {"1", inner, "1"} as AWFY reads it.
pub fn lua_vm(inner: &[u8]) -> Vm {
    let (mut vm, _) = vm_with_mix().unwrap();
    crate::lib::open_all(&mut vm);
    // Lua's `load` until the generated compiler (the second projection) takes it over.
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

/// The generated Lua compiler as the binary carries it, natively compiled (`native::luagen`),
/// installed on `vm`: its generating function, rooted in `r`.
pub fn native_compiler(vm: &mut Vm, r: &mut Roots) -> Value {
    let f = crate::qc::native::luagen::install(vm).unwrap_or_else(|e| panic!("{}", shown(vm, e)));
    r.push(vm, f)
}

/// One AWFY program's compile costs in work, source tree to prototype: the generated compiler's
/// (its residual, then that compiled by the bootstrap) and lua.qc's, both natively compiled. Each
/// is one run on its own fresh VM, so the count does not depend on what ran before.
fn costs(name: &str) -> (u64, u64) {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let generated = {
        let mut vm = lua_vm(b"1");
        vm.rooted(|vm, roots| {
            let chunk = crate::lua::load::source(vm, &src, name).unwrap();
            let chunk = roots.push(vm, chunk);
            let f = native_compiler(vm, roots);
            work(vm, |vm| {
                let mark = vm.blocks.mark();
                let residual = project::generate(vm, roots, f, chunk, "lua").unwrap_or_else(|e| panic!("{e}"));
                _ = boot::residual(vm, residual, name).unwrap_or_else(|e| panic!("{e}"));
                vm.blocks.truncate(mark);
            })
        })
    };
    let hand = {
        let mut vm = lua_vm(b"1");
        vm.rooted(|vm, roots| {
            let chunk = crate::lua::load::source(vm, &src, name).unwrap();
            let chunk = roots.push(vm, chunk);
            let label = vm.string(name.as_bytes());
            let compile = vm.get_global("lua-compile");
            work(vm, |vm| _ = vm.call(compile, &[chunk, label]).unwrap_or_else(|e| panic!("{}", shown(vm, e))))
        })
    };
    (generated, hand)
}

laws! {

/// The generated Lua compiler costs no more than lua.qc on each AWFY program (within
/// EXPECTED_RATIO until it does).
#[law]
fn generated_lua_compiler_is_cheapest() {
    // The compile recurses deeply in a debug build, past a test thread's default stack.
    std::thread::Builder::new().stack_size(256 << 20).spawn(|| {
        // QL_AWFY names one program, to measure it alone (callgrind).
        let only = std::env::var("QL_AWFY").ok();
        // The first compile in a process writes the images beside the executable and memoizes the
        // generating extension, so it would count work the rest do not: warm up on one program
        // (not measured), and every measured compile sees the same caches whatever the disk holds.
        if let Some(first) = stems(AWFY_DIR).first() {
            _ = costs(first);
        }
        let ratios: Vec<(String, f64)> = stems(AWFY_DIR).into_iter().filter(|n| only.as_ref().is_none_or(|o| o == n)).map(|n| {
            let (g, h) = costs(&n);
            let r = g as f64 / h as f64;
            (n, r)
        }).collect();
        let worst = ratios.iter().map(|(_, r)| *r).fold(0.0, f64::max);
        let shown: Vec<String> = ratios.iter().map(|(n, r)| format!("{n} {r:.4}")).collect();
        eprintln!("generated / lua.qc compile work: worst {worst:.4} (law: 1, expected until then: {EXPECTED_RATIO})\n{}", shown.join("\n"));
        assert!(worst <= EXPECTED_RATIO, "the generated Lua compiler got dearer: {worst:.4} > {EXPECTED_RATIO}");
    }).unwrap().join().unwrap_or_else(|e| std::panic::resume_unwind(e));
}

}
