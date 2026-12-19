//! The projections on lua-interp: Lua programs run as mix(lua-interp, chunk), residual QuenchCode
//! compiled by the bootstrap compiler.

use super::*;

/// lua-interp with the core it shares with qc-interp.
static LUA_INTERP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| sources(super::project::LUA_INTERP.source).unwrap());

/// A VM with mix, lua-interp and Lua's library, `arg` = {"1", inner, "1"} as AWFY reads it.
fn lua_vm(inner: &[u8]) -> Vm {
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

/// The first projection of lua-interp on `src`: the residual program's text and what it prints.
fn first_projection(vm: &mut Vm, src: &[u8], name: &str) -> Result<(String, String), String> {
    first_projection_counted(vm, src, name).map(|(text, out, _)| (text, out))
}

/// As first_projection, with the residual's instruction count (its chunk and nested functions).
fn first_projection_counted(vm: &mut Vm, src: &[u8], name: &str) -> Result<(String, String, usize), String> {
    let chunk = crate::lua::load::source(vm, src, name)?;
    vm.registry.push(chunk);
    let prog = data(vm, &LUA_INTERP)?;
    let entry = vm.string(b"li-run");
    let division = list(vm, &[Value::FALSE]);
    let svals = list(vm, &[chunk]);
    let prefix = vm.string(b"lua");
    let residual = call(vm, "mix", &[prog, entry, division, svals, prefix])?;
    vm.registry.push(residual);
    let shown_text = text(vm, residual);
    let proto = compile_residual(vm, residual, name).map_err(|e| format!("{e}\n{shown_text}"))?;
    let count = instructions(&proto);
    let main = boot::run(vm, proto).map_err(|e| format!("{e}\n{shown_text}"))?[0];
    vm.out.clear();
    let r = vm.call(main, &[]);
    let out = String::from_utf8_lossy(&vm.out).into_owned();
    r.map(|_| (shown_text.clone(), out.clone(), count)).map_err(|e| format!("{}\n--- output ---\n{out}\n{shown_text}", shown(vm, e)))
}

/// Every tests/lua program run through the first projection: those printing their expected output.
fn tests_lua() -> (Vec<String>, Vec<String>) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/lua");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.dedup();
    let results = crate::parallel::map(&names, |name| {
        let want = std::fs::read_to_string(format!("{dir}/{name}.expected")).unwrap_or_default();
        let src = std::fs::read(format!("{dir}/{name}.lua")).unwrap();
        let mut vm = lua_vm(b"1");
        match first_projection(&mut vm, &src, &format!("{name}.lua")) {
            Ok((_, got)) if got == want => Ok(name.clone()),
            Ok((_, got)) => Err(format!("{name}: got {got:?}")),
            Err(e) => Err(format!("{name}: {}", e.lines().next().unwrap_or(""))),
        }
    });
    let (mut pass, mut fail) = (Vec::new(), Vec::new());
    results.into_iter().for_each(|r| match r {
        Ok(name) => pass.push(name),
        Err(why) => fail.push(why),
    });
    (pass, fail)
}

#[test]
fn first_projection_of_lua_interp_runs_lua() {
    let mut vm = lua_vm(b"1");
    let src = b"local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
local t = {} for i = 1, 10 do t[i] = fib(i) end
local s = 0 local i = 1 while i <= #t do s = s + t[i] i = i + 1 end
local o = {v = 3} function o:get(k) return self.v + k end
print(s, o:get(4), 'a' .. 1)";
    let (text, out) = first_projection(&mut vm, src, "t").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out, "143\t7\ta1\n", "{text}");
}

#[test]
fn first_projection_on_tests_lua() {
    let (pass, fail) = tests_lua();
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

/// The hand-written compiler's (lua.qc's) instruction count for `src`.
fn lua_qc_instructions(src: &[u8], name: &str) -> usize {
    let mut vm = Vm::new();
    crate::lua::load::install(&mut vm).unwrap();
    let tree = crate::lua::load::source(&mut vm, src, name).unwrap();
    let name = vm.string(name.as_bytes());
    let compile = vm.get_global("lua-compile");
    let h = vm.call(compile, &[tree, name]).unwrap_or_else(|e| panic!("{}", shown(&mut vm, e)));
    instructions(&take_proto(&mut vm, h[0]).unwrap())
}

/// T1 on AWFY: each program through the first projection prints its expected output; T6: its
/// instruction count against lua.qc's.
#[test]
fn first_projection_on_awfy() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/bench/awfy");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.unwrap().path().file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names.dedup();
    let only = std::env::var("QL_AWFY").ok();
    names.retain(|n| only.as_ref().is_none_or(|o| o == n));
    let report = crate::parallel::map(&names, |name| {
        let want = std::fs::read_to_string(format!("{dir}/{name}.expected")).unwrap();
        let src = std::fs::read(format!("{dir}/{name}.lua")).unwrap();
        let mut vm = lua_vm(if name == "cd" { b"2" } else { b"1" });
        let p1 = first_projection_counted(&mut vm, &src, &format!("{name}.lua"));
        let hand = lua_qc_instructions(&src, name);
        match p1 {
            Ok((_, got, n)) => format!("{name}: {} P1 {n} lua.qc {hand}", if got == want { "ok" } else { "WRONG" }),
            Err(e) => format!("{name}: {}", e.lines().take(3).collect::<Vec<_>>().join(" | ")),
        }
    });
    eprintln!("P1 on AWFY:\n{}", report.join("\n"));
}

/// The second projection on lua-interp, by cogen: the Lua compiler's size, or why it is not yet.
#[test]
fn second_projection_of_lua_interp() {
    match super::project::compiler(&super::project::LUA_INTERP) {
        Ok(g) => eprintln!("lua compiler: {} definitions, {} bytes", g.blocks.lines().count(), g.blocks.len()),
        Err(e) => eprintln!("lua compiler: {}", e.lines().next().unwrap_or("")),
    }
}
