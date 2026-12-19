//! The projections on lua-interp: Lua programs run as mix(lua-interp, chunk), residual QuenchCode
//! compiled by the bootstrap compiler.

use super::*;
use super::lua_cost::{AWFY_DIR, LUA_INTERP, compiler_fn, lua_vm, stems};
use crate::vm::Roots;
use crate::qc::primitives::take_proto;
use crate::laws;

laws! {

/// How a Lua chunk becomes residual QuenchCode: the first projection (mix on lua-interp), or the
/// second (the Lua compiler cogen made of lua-interp, its residual Blocks).
#[derive(Clone, Copy)]
enum Projection<'a> {
    First,
    Second(&'a str),
}

/// The residual program of `chunk` by the projection, rooted in `r`.
fn residual_of(vm: &mut Vm, r: &mut Roots, by: Projection, chunk: Value) -> Result<Value, String> {
    let residual = match by {
        Projection::First => {
            let prog = data(vm, &LUA_INTERP)?;
            let entry = vm.string(b"li-run");
            let division = list(vm, &[Value::FALSE]);
            let svals = list(vm, &[chunk]);
            let prefix = vm.string(b"lua");
            call(vm, "mix", &[prog, entry, division, svals, prefix])?
        }
        Projection::Second(compiler) => {
            let f = compiler_fn(vm, r, compiler)?;
            super::project::generate(vm, r, f, chunk, "lua")?
        }
    };
    Ok(r.push(vm, residual))
}

/// The first projection of lua-interp on `src`: the residual program's text and what it prints.
fn first_projection(vm: &mut Vm, src: &[u8], name: &str) -> Result<(String, String), String> {
    projection_counted(vm, Projection::First, src, name).map(|(text, out, _)| (text, out))
}

/// A projection of lua-interp on `src`: the residual's text, what it prints and its instruction
/// count (its chunk and nested functions).
fn projection_counted(vm: &mut Vm, by: Projection, src: &[u8], name: &str) -> Result<(String, String, usize), String> {
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, src, name)?;
        let chunk = r.push(vm, chunk);
        let residual = residual_of(vm, r, by, chunk)?;
        let shown_text = text(vm, residual);
        let proto = compile_residual(vm, residual, name).map_err(|e| format!("{e}\n{shown_text}"))?;
        let count = instructions(&proto);
        let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
        vm.out.clear();
        let ran = vm.call(main, &[]);
        let out = String::from_utf8_lossy(&vm.out).into_owned();
        ran.map(|_| (shown_text.clone(), out.clone(), count)).map_err(|e| format!("{}\n--- output ---\n{out}\n{shown_text}", shown(vm, e)))
    })
}

/// tests/lua and bench/awfy, by file stem, sorted.
const CORPUS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/lua");


/// The corpus's programs, and the AWFY programs (those QL_AWFY names, or all).
fn corpus_names() -> Vec<String> {
    stems(CORPUS_DIR)
}

fn awfy_names() -> Vec<String> {
    let only = std::env::var("QL_AWFY").ok();
    stems(AWFY_DIR).into_iter().filter(|n| only.as_ref().is_none_or(|o| o == n)).collect()
}

/// One program of a report: a tests/lua program's check, or an AWFY program's report line.
enum Program {
    Corpus(String),
    Awfy(String),
}

/// What a program's check or report came to: an AWFY program's report line, and whether it
/// keeps the Jones-optimality law.
enum Outcome {
    Corpus(Result<String, String>),
    Awfy(String, bool),
}

fn run_program(by: Projection, p: &Program) -> Outcome {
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
    let want = std::fs::read_to_string(format!("{CORPUS_DIR}/{name}.expected")).unwrap_or_default();
    let src = std::fs::read(format!("{CORPUS_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(b"1");
    match projection_counted(&mut vm, by, &src, &format!("{name}.lua")) {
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
/// corpus needs running through one of them only (the second, `second_projection_of_lua_interp`).
#[law]
fn second_projection_of_lua_interp_is_the_first() {
    let g = super::project::compiler(&super::project::LUA_INTERP).unwrap();
    let by = |p: Projection| projection_counted(&mut lua_vm(b"1"), p, SAMPLE, "t").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(by(Projection::Second(&g.blocks)), by(Projection::First));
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
        let path = if name.contains('/') { name.clone() } else { format!("{}/tests/lua/{name}.lua", env!("CARGO_MANIFEST_DIR")) };
        let src = std::fs::read(path).unwrap();
        let mut vm = lua_vm(b"1");
        match first_projection(&mut vm, &src, &name) {
            Ok((text, out)) => eprintln!("{text}\n--- output ---\n{out}"),
            Err(e) => eprintln!("{e}"),
        }
    }
}

/// Runs the QuenchCode QC_PROBE holds through the bootstrap compiler, for debugging.
#[test]
fn probe_qc() {
    if let Ok(src) = std::env::var("QC_PROBE") {
        let mut vm = lua_vm(b"1");
        let r = load_source(&mut vm, &src, "probe");
        eprintln!("{r:?}\n{}", String::from_utf8_lossy(&vm.out));
    }
}

/// The hand-written compiler's (lua.qc's) instruction count for each AWFY program, compiled once
/// per process: the report that asks for it and any other that does share the one compile.
static HAND: std::sync::Mutex<Vec<(String, std::sync::Arc<std::sync::OnceLock<usize>>)>> = std::sync::Mutex::new(Vec::new());

fn lua_qc_instructions(name: &str) -> usize {
    let slot = {
        let mut memo = HAND.lock().unwrap_or_else(|e| e.into_inner());
        match memo.iter().find(|(n, _)| n == name) {
            Some((_, s)) => s.clone(),
            None => {
                let s = std::sync::Arc::new(std::sync::OnceLock::new());
                memo.push((name.to_string(), s.clone()));
                s
            }
        }
    };
    *slot.get_or_init(|| compile_with_lua_qc(name))
}

fn compile_with_lua_qc(name: &str) -> usize {
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = Vm::new();
    crate::lua::load::install(&mut vm).unwrap();
    let tree = crate::lua::load::source(&mut vm, &src, name).unwrap();
    let name = vm.string(name.as_bytes());
    let compile = vm.get_global("lua-compile");
    let h = vm.call(compile, &[tree, name]).unwrap_or_else(|e| panic!("{}", shown(&mut vm, e)));
    instructions(&take_proto(&mut vm, h[0]).unwrap())
}

/// One AWFY program through a projection: whether it prints its expected output, and its
/// instruction count against lua.qc's (T6); whether it keeps the law, Jones optimality: the
/// residual prints the expected output in no more instructions than lua.qc's compile.
fn report_awfy(by: Projection, name: &str) -> (String, bool) {
    let want = std::fs::read_to_string(format!("{AWFY_DIR}/{name}.expected")).unwrap();
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(if name == "cd" { b"2" } else { b"1" });
    let got = projection_counted(&mut vm, by, &src, &format!("{name}.lua"));
    match got {
        Ok((_, got, n)) => {
            let hand = lua_qc_instructions(name);
            (format!("{name}: {} {} {n} lua.qc {hand}", if got == want { "ok" } else { "WRONG" }, label(by)), got == want && n <= hand)
        }
        Err(e) => (format!("{name}: {}", e.lines().take(3).collect::<Vec<_>>().join(" | ")), false),
    }
}

fn label(by: Projection) -> &'static str {
    match by {
        Projection::First => "P1",
        Projection::Second(_) => "P2",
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

/// The second projection on lua-interp, by cogen: the Lua compiler, run on tests/lua and AWFY. The
/// AWFY programs go first (the longest), and both kinds run as one parallel batch.
#[law]
fn second_projection_of_lua_interp() {
    let g = match super::project::compiler(&super::project::LUA_INTERP) {
        Ok(g) => g,
        Err(e) => return eprintln!("lua compiler: {}", e.lines().next().unwrap_or("")),
    };
    eprintln!("lua compiler: {} definitions, {} bytes", g.blocks.lines().count(), g.blocks.len());
    let by = Projection::Second(&g.blocks);
    let jobs: Vec<Program> = awfy_names().into_iter().map(Program::Awfy).chain(corpus_names().into_iter().map(Program::Corpus)).collect();
    let (mut pass, mut fail, mut lines, mut unlawful) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for o in crate::parallel::map(&jobs, |p| run_program(by, p)) {
        match o {
            Outcome::Corpus(Ok(name)) => pass.push(name),
            Outcome::Corpus(Err(why)) => fail.push(why),
            Outcome::Awfy(line, lawful) => {
                if !lawful {
                    unlawful.push(line.clone());
                }
                lines.push(line);
            }
        }
    }
    eprintln!("P2 on tests/lua: {} pass, {} fail\n{}", pass.len(), fail.len(), fail.join("\n"));
    eprintln!("P2 on AWFY:\n{}", lines.join("\n"));
    assert!(fail.is_empty(), "P2 fails on tests/lua");
    assert!(unlawful.is_empty(), "P2 is not Jones-optimal on AWFY (residual instructions <= lua.qc's):\n{}", unlawful.join("\n"));
}

/// The committed Lua compiler (qc/gen/lua-compiler.qc) on the AWFY program QL_GE names, for
/// measuring the second projection alone: `callgrind --toggle-collect='*project::generate*'`.
#[test]
fn generated_compiler_probe() {
    let Ok(name) = std::env::var("QL_GE") else { return };
    let blocks = std::fs::read_to_string(super::lua_cost::LUA_COMPILER).unwrap();
    let src = std::fs::read(format!("{AWFY_DIR}/{name}.lua")).unwrap();
    let mut vm = lua_vm(b"1");
    vm.rooted(|vm, r| {
        let chunk = crate::lua::load::source(vm, &src, &name).unwrap();
        let chunk = r.push(vm, chunk);
        residual_of(vm, r, Projection::Second(&blocks), chunk).unwrap();
    });
    #[cfg(feature = "prof")]
    crate::vm::prof::report();
}

}
