//! The projections on lua-interp: Lua programs run as mix(lua-interp, chunk), residual QuenchCode
//! compiled by the QuenchCode emitter.

use super::*;
use super::lua_cost::{AWFY_DIR, lua_vm, stems};
use crate::vm::Roots;
use crate::laws;

laws! {

/// How a Lua chunk becomes residual QuenchCode: the first projection (mix on lua-interp), or the
/// second: the Lua compiler cogen makes of lua-interp, natively compiled (qc/gen/lua-compiler.qc,
/// which `seed_lua_compiler_is_cogen_of_lua_interp` proves cogen's).
#[derive(Clone, Copy)]
pub(super) enum Projection {
    First,
    Second,
}

/// The residual program of `chunk` by the projection, rooted in `r`.
fn residual_of(vm: &mut Vm, r: &mut Roots, by: Projection, chunk: Value) -> Result<Value, String> {
    let residual = match by {
        Projection::First => project::first(vm, &project::LUA_INTERP, chunk)?,
        Projection::Second => {
            // The generator the VM installed: a second native install would split its constants.
            let f = crate::lua::load::generator(vm);
            super::project::generate(vm, r, f, chunk, "lua")?
        }
    };
    Ok(r.push(vm, residual))
}

/// The first projection of lua-interp on `src`: the residual program's text and what it prints.
fn first_projection(vm: &mut Vm, src: &[u8], name: &str) -> Result<(String, String), String> {
    project_with(vm, Projection::First, src, name, |_| ()).map(|(text, out, _)| (text, out))
}

/// A projection of lua-interp on `src`: the residual's text, what it prints and its instruction
/// count (its chunk and nested functions).
fn projection_counted(vm: &mut Vm, by: Projection, src: &[u8], name: &str) -> Result<(String, String, usize), String> {
    project_with(vm, by, src, name, instructions)
}

/// Semantic checks can run the residual without collecting instruction counts.
fn project_with<T>(
    vm: &mut Vm,
    by: Projection,
    src: &[u8],
    name: &str,
    inspect: impl FnOnce(&Proto) -> T,
) -> Result<(String, String, T), String> {
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, src, name)?;
        let chunk = r.push(vm, chunk);
        let residual = residual_of(vm, r, by, chunk)?;
        let shown_text = text(vm, residual);
        let proto = boot::residual(vm, residual, name).map_err(|e| format!("{e}\n{shown_text}"))?;
        let info = inspect(&proto);
        vm.out.clear();
        let ran = boot::run(vm, proto);
        let out = String::from_utf8_lossy(&vm.out).into_owned();
        ran.map_err(|e| format!("{e}\n--- output ---\n{out}\n{shown_text}"))?;
        Ok((shown_text, out, info))
    })
}

/// The conformance scripts and their expected outputs, relative to the repository root.
pub use crate::LUA_TESTS_DIR as CORPUS_DIR;

pub fn corpus_programs() -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut paths = std::fs::read_dir(crate::root().join(CORPUS_DIR))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "lua"))
        .collect::<Vec<_>>();
    paths.sort();
    Ok(paths)
}

pub(super) fn corpus_names() -> Vec<String> {
    corpus_programs().expect("Lua corpus").iter()
        .filter_map(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect()
}

pub(super) fn awfy_names() -> Vec<String> {
    let only = std::env::var("QL_AWFY").ok();
    stems(AWFY_DIR).into_iter().filter(|n| only.as_ref().is_none_or(|o| o == n)).collect()
}

/// One program of a report: a tests/lua program's check, or an AWFY program's report line.
pub(super) enum Program {
    Corpus(String),
    Awfy(String),
}

/// What a program's check or report came to: an AWFY program's report line, and whether it
/// keeps the Jones-optimality law.
pub(super) enum Outcome {
    Corpus(Result<String, String>),
    Awfy(String, bool),
}

pub(super) fn run_program(by: Projection, p: &Program) -> Outcome {
    match p {
        Program::Corpus(name) => Outcome::Corpus(check_corpus(by, name)),
        Program::Awfy(name) => {
            let (line, lawful) = report_awfy(by, name);
            Outcome::Awfy(line, lawful)
        }
    }
}

/// A tests/lua program through a projection: its name when it prints its expected output.
fn check_corpus(by: Projection, name: &str) -> Result<String, String> {
    let dir = crate::root().join(CORPUS_DIR);
    let want = std::fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap_or_default();
    let src = std::fs::read(dir.join(format!("{name}.lua"))).unwrap();
    let mut vm = lua_vm(b"1");
    match project_with(&mut vm, by, &src, &format!("{name}.lua"), |_| ()) {
        Ok((_, got, _)) if got == want => Ok(name.to_string()),
        Ok((_, got, _)) => Err(format!("{name}: got {got:?}")),
        Err(e) => Err(format!("{name}: {}", e.lines().next().unwrap_or(""))),
    }
}

/// Every tests/lua program run through a projection: those printing their expected output.
#[cfg(test)]
fn tests_lua(by: Projection) -> (Vec<String>, Vec<String>) {
    let results = crate::parallel::map(&corpus_names(), |name| check_corpus(by, name));
    let (mut pass, mut fail) = (Vec::new(), Vec::new());
    results.into_iter().for_each(|r| match r {
        Ok(name) => pass.push(name),
        Err(why) => fail.push(why),
    });
    (pass, fail)
}

const SAMPLE: &[u8] = b"local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
local t = {} for i = 1, 10 do t[i] = fib(i) end
local s = 0 local i = 1 while i <= #t do s = s + t[i] i = i + 1 end
local o = {v = 3} function o:get(k) return self.v + k end
print(s, o:get(4), 'a' .. 1)";

#[law]
fn first_projection_of_lua_interp_runs_lua() {
    let mut vm = lua_vm(b"1");
    let (text, out) = first_projection(&mut vm, SAMPLE, "t").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, "143\t7\ta1\n", "{text}");
}

/// The second projection's Lua compiler makes what the first projection makes: so the whole
/// corpus needs running through one of them only (the second, `jones/lua_second_projection`).
#[law]
fn second_projection_of_lua_interp_is_the_first() {
    let by = |p: Projection| projection_counted(&mut lua_vm(b"1"), p, SAMPLE, "t").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(by(Projection::Second), by(Projection::First));
}

/// Specialization is pure with respect to its static Lua tree: projecting the same rooted chunk
/// twice must leave the tree intact and produce byte-for-byte identical residuals. This catches
/// accidental mutation in either the interpreter's annotations or cogen's compiler state.
#[law]
fn lua_projection_is_repeatable_and_preserves_chunk() {
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, SAMPLE, "purity.lua").unwrap();
        let chunk = r.push(vm, chunk);
        let before = crate::qc::mix::text(vm, chunk);
        let p1 = residual_of(vm, r, Projection::First, chunk).unwrap();
        let first = text(vm, p1);
        let after_p1 = text(vm, chunk);
        let p2 = residual_of(vm, r, Projection::Second, chunk).unwrap();
        let second = text(vm, p2);
        assert_eq!(after_p1, before, "P1 changed the static Lua chunk");
        assert_eq!(text(vm, chunk), before, "P2 changed the static Lua chunk");
        assert_eq!(first, second, "P1/P2 residual mismatch");
        let again = residual_of(vm, r, Projection::First, chunk).unwrap();
        assert_eq!(text(vm, again), first, "repeated P1 changed its residual");
    });
}

/// Compare both compiler paths on every conformance script independently
/// of the AWFY instruction checks. The regular suite runs P2 on this corpus.
#[test]
#[ignore = "standalone differential check of both Lua projections"]
fn lua_projection_equivalence_on_corpus() {
    let names = corpus_names();
    assert!(!names.is_empty());
    crate::parallel::map(&names, |name| {
        let script = format!("{name}.lua");
        let dir = crate::root().join(CORPUS_DIR);
        let src = std::fs::read(dir.join(&script)).unwrap();
        let expected = std::fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap_or_default();
        let run = |by| project_with(&mut lua_vm(b"1"), by, &src, &script, |_| ())
            .unwrap_or_else(|e| panic!("{script}: {e}"));
        let (first, output, ()) = run(Projection::First);
        assert_eq!(output, expected, "{script} P1");
        let (second, output, ()) = run(Projection::Second);
        assert_eq!(output, expected, "{script} P2");
        assert_eq!(first, second, "{script} residual mismatch");
    });
}

/// The corpus by the first projection, a report on request (QL_P1): the second projection makes
/// the same residuals (`second_projection_of_lua_interp_is_the_first`) and runs the corpus.
#[test]
fn first_projection_on_tests_lua() {
    if std::env::var("QL_P1").is_err() {
        return;
    }
    let (pass, fail) = tests_lua(Projection::First);
    eprintln!("P1 on tests/lua: {} pass, {} fail\n{}", pass.len(), fail.len(), fail.join("\n"));
}

/// Prints the residual of the tests/lua program QL_PROBE names, for debugging.
#[test]
fn probe_residual() {
    if let Ok(name) = std::env::var("QL_PROBE") {
        let path = if name.contains('/') { std::path::PathBuf::from(&name) } else { crate::root().join(CORPUS_DIR).join(format!("{name}.lua")) };
        let src = std::fs::read(path).unwrap();
        let mut vm = lua_vm(b"1");
        match first_projection(&mut vm, &src, &name) {
            Ok((text, out)) => eprintln!("{text}\n--- output ---\n{out}"),
            Err(e) => eprintln!("{e}"),
        }
    }
}

/// Runs the QuenchCode QC_PROBE holds through the QuenchCode emitter, for debugging.
#[test]
fn probe_qc() {
    if let Ok(src) = std::env::var("QC_PROBE") {
        let mut vm = lua_vm(b"1");
        let r = load_source(&mut vm, &src, "probe");
        eprintln!("{r:?}\n{}", String::from_utf8_lossy(&vm.out));
    }
}

/// lua.qc's instruction count per AWFY program, frozen when lua.qc was deleted: the ceiling each
/// residual's instructions (its chunk and nested functions) must stay at or under. Shrink-only,
/// never widened.
const HAND_INSTRUCTIONS: &[(&str, usize)] = &[
    ("bounce", 1266),
    ("cd", 2852),
    ("deltablue", 2597),
    ("havlak", 2335),
    ("json", 2357),
    ("list", 227),
    ("mandelbrot", 319),
    ("nbody", 502),
    ("permute", 182),
    ("queens", 239),
    ("richards", 1031),
    ("sieve", 160),
    ("storage", 1189),
    ("towers", 232),
];

/// The frozen lua.qc instruction ceiling of AWFY program `name`.
fn hand_instructions(name: &str) -> usize {
    HAND_INSTRUCTIONS.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no frozen lua.qc instruction count for {name}")).1
}

/// One AWFY program through a projection: whether it prints its expected output, and its
/// instruction count against lua.qc's frozen ceiling (T6); whether it keeps the law, Jones
/// optimality: the residual prints the expected output in no more instructions than lua.qc's.
pub(super) fn report_awfy(by: Projection, name: &str) -> (String, bool) {
    let want = std::fs::read_to_string(format!("{AWFY_DIR}/{name}.expected")).unwrap();
    let got = awfy_projected(by, name);
    match got {
        Ok((_, got, n)) => {
            let ceiling = hand_instructions(name);
            (format!("{name}: {} {} {n} lua.qc {ceiling}", if got == want { "ok" } else { "WRONG" }, label(by)), got == want && n <= ceiling)
        }
        Err(e) => (format!("{name}: {}", e.lines().take(3).collect::<Vec<_>>().join(" | ")), false),
    }
}

/// The residual text of an AWFY program through a projection: its typed-residue count's input.
pub(super) fn awfy_residual_text(by: Projection, name: &str) -> Result<String, String> {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).map_err(|e| e.to_string())?;
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, &src, &format!("{name}.lua"))?;
        let chunk = r.push(vm, chunk);
        let residual = residual_of(vm, r, by, chunk)?;
        Ok(text(vm, residual))
    })
}

/// An AWFY program's projection: the residual's text, what it prints and its instruction count.
type Projected = Result<(String, String, usize), String>;

/// Each AWFY program's projection, made once per process: the laws read the same residuals.
static AWFY_PROJECTED: Memo<Projected> = Memo::new();

/// The projection of AWFY program `name` by `by`, made on first use (the cell is taken under the
/// lock, and made outside it, so programs project in parallel).
fn awfy_projected(by: Projection, name: &str) -> Projected {
    AWFY_PROJECTED.get(format!("{}{name}", label(by)), || {
        let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
        let mut vm = lua_vm(if name == "cd" { b"2" } else { b"1" });
        projection_counted(&mut vm, by, &src, &format!("{name}.lua"))
    })
}

/// A value made once per process under its key, shared by the tests that read it. A key's value is
/// made by the first test that asks for it, and the others wait for it: the work is done once.
pub(super) struct Memo<V>(std::sync::Mutex<Option<std::collections::HashMap<String, std::sync::Arc<std::sync::OnceLock<V>>>>>);

impl<V: Clone> Memo<V> {
    pub(super) const fn new() -> Memo<V> {
        Memo(std::sync::Mutex::new(None))
    }

    /// The value under `key`, made by `make` if none is yet (outside the lock, so keys make in parallel).
    pub(super) fn get(&self, key: String, make: impl FnOnce() -> V) -> V {
        let cell = self.0.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).entry(key).or_default().clone();
        cell.get_or_init(make).clone()
    }
}

fn label(by: Projection) -> &'static str {
    match by {
        Projection::First => "P1",
        Projection::Second => "P2",
    }
}

/// Each AWFY program through a projection, one report line each.
#[cfg(test)]
fn awfy(by: Projection) -> Vec<String> {
    crate::parallel::map(&awfy_names(), |name| report_awfy(by, name).0)
}

/// T1 on AWFY by the first projection, with T6, on request (QL_P1).
#[test]
fn first_projection_on_awfy() {
    if std::env::var("QL_P1").is_err() {
        return;
    }
    eprintln!("P1 on AWFY:\n{}", awfy(Projection::First).join("\n"));
}

/// The committed Lua compiler (qc/gen/lua-compiler.qc) on the AWFY program QL_GE names, for
/// measuring the second projection alone: `callgrind --toggle-collect='*project::generate*'`.
#[test]
fn generated_compiler_probe() {
    let Ok(name) = std::env::var("QL_GE") else { return };
    let blocks = std::fs::read_to_string(crate::root().join(super::project::LUA_COMPILER_PATH)).unwrap();
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, &src, &name).unwrap();
        let chunk = r.push(vm, chunk);
        let f = super::lua_cost::compiler_fn(vm, r, &blocks).unwrap();
        super::project::generate(vm, r, f, chunk, "lua").unwrap();
    });
    #[cfg(feature = "prof")]
    crate::vm::prof::report();
}

}
