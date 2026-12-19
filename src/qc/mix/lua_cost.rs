//! The cost law of the second projection: the Lua compiler cogen makes of lua-interp
//! (qc/gen/lua-compiler.qc) compiles each AWFY program at no more cost than the hand-written one
//! (lua.qc), so the generated compiler is the cheapest. Both run natively compiled, and each is
//! measured from the source tree to the prototype. Cost is the compile's CPU time on its own
//! thread (what other processes and threads do is not counted), the least of a few runs.

use std::time::Duration;

use super::*;
use crate::laws;

/// The AWFY programs.
pub const AWFY_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
/// The committed generated Lua compiler.
pub const LUA_COMPILER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/qc/gen/lua-compiler.qc");
/// Runs of each compile; the least is its cost.
const RUNS: usize = 3;
/// The law is cost(generated) <= cost(lua.qc) on every program. Until it holds, it holds with this
/// factor (the worst ratio measured when it was last lowered, with timing noise), so no change
/// makes the generated compiler dearer; lower it as the compiler gets cheaper, to 1.
const EXPECTED_RATIO: f64 = 6.0;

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
    let program = data(&mut vm, blocks)?;
    let proto = compile_residual(&mut vm, program, "luac")?;
    Ok(vm.with_blocks(|vm, b| crate::qc::image::write(vm, b, &proto)))
}

/// The generated Lua compiler (`blocks`, its text) as a function of `vm`, rooted.
pub fn compiler_fn(vm: &mut Vm, blocks: &str) -> Result<Value, String> {
    let bytes = compiler_image(blocks)?;
    let proto = vm.with_blocks(|vm, b| crate::qc::image::read(vm, b, bytes))?;
    let f = boot::run(vm, proto)?[0];
    vm.registry.push(f);
    Ok(f)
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

unsafe extern "C" {
    fn clock_gettime(clock: i32, ts: *mut [i64; 2]) -> i32;
}

/// `CLOCK_THREAD_CPUTIME_ID`: the CPU time of the calling thread.
const THREAD_CPU_TIME: i32 = 3;

/// The calling thread's CPU time so far.
fn cpu_time() -> Duration {
    let mut ts = [0i64; 2];
    // SAFETY: `ts` is a timespec (seconds, nanoseconds) the call fills.
    unsafe { clock_gettime(THREAD_CPU_TIME, &mut ts) };
    Duration::new(ts[0] as u64, ts[1] as u32)
}

/// The least CPU time of RUNS runs of `f`.
fn least(mut f: impl FnMut()) -> Duration {
    (0..RUNS)
        .map(|_| {
            let t = cpu_time();
            f();
            cpu_time() - t
        })
        .min()
        .unwrap_or_default()
}

/// The generated Lua compiler as the binary carries it, natively compiled (`native::luagen`),
/// installed on `vm`: its generating function, rooted.
pub fn native_compiler(vm: &mut Vm) -> Value {
    let f = crate::qc::native::luagen::install(vm).unwrap_or_else(|e| panic!("{}", shown(vm, e)));
    vm.registry.push(f);
    f
}

/// One AWFY program's compile costs, source tree to prototype: the generated compiler's (its
/// residual, then that compiled by the bootstrap) and lua.qc's, both natively compiled.
fn costs(name: &str) -> (Duration, Duration) {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(b"1");
    let chunk = crate::lua::load::source(&mut vm, &src, name).unwrap();
    vm.registry.push(chunk);
    let f = native_compiler(&mut vm);
    let generated = least(|| {
        let r = project::generate(&mut vm, f, chunk, "lua").unwrap_or_else(|e| panic!("{e}"));
        _ = boot::residual(&mut vm, r, name).unwrap_or_else(|e| panic!("{e}"));
    });
    let label = vm.string(name.as_bytes());
    let compile = vm.get_global("lua-compile");
    let hand = least(|| _ = vm.call(compile, &[chunk, label]).unwrap_or_else(|e| panic!("{}", shown(&mut vm, e))));
    (generated, hand)
}

laws! {

/// The generated Lua compiler costs no more than lua.qc on each AWFY program (within
/// EXPECTED_RATIO until it does).
#[law]
fn generated_lua_compiler_is_cheapest() {
    // QL_AWFY names one program, to measure it alone (callgrind).
    let only = std::env::var("QL_AWFY").ok();
    let ratios: Vec<(String, f64)> = stems(AWFY_DIR).into_iter().filter(|n| only.as_ref().is_none_or(|o| o == n)).map(|n| {
        let (g, h) = costs(&n);
        let r = g.as_secs_f64() / h.as_secs_f64();
        (n, r)
    }).collect();
    let worst = ratios.iter().map(|(_, r)| *r).fold(0.0, f64::max);
    let shown: Vec<String> = ratios.iter().map(|(n, r)| format!("{n} {r:.2}")).collect();
    eprintln!("generated / lua.qc compile cost: worst {worst:.2} (law: 1, expected until then: {EXPECTED_RATIO})\n{}", shown.join("\n"));
    assert!(worst <= EXPECTED_RATIO, "the generated Lua compiler got dearer: {worst:.2} > {EXPECTED_RATIO}");
}

}
