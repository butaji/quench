#![cfg(all(feature = "source", feature = "wasm"))]
//! Exercise the CD field controls in the VM independently of Node bootstrap.
//! Only the argv and output observations are supplied by the test.
extern crate quench_layers;

use quench_runtime::{jit_mode, DepthCap, Engine, Runtime, SystemHost, TierEvent};

fn check(name: &str, source: &str, expected: [i32; 2], cap: DepthCap) {
    let mode = jit_mode::install(cap);
    let script = format!(
        r#"
        function run(process, console) {{ {source} }}
        function verify(args, expected) {{
            let calls = 0;
            run({{argv: args}}, {{log(value) {{
                if (value !== expected) throw new Error('wrong result ' + value);
                ++calls;
            }}}});
            if (calls !== 1) throw new Error('wrong output count');
        }}
        for (let i = 0; i < 256; ++i) {{
            verify(['quench', 'test'], {});
            verify(['quench', 'test', 'run'], {});
        }}
    "#,
        expected[0], expected[1]
    );
    let program = Engine::specialize(&script, name).unwrap();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(mode);
    runtime.execute(&program).unwrap();
    eprintln!(
        "{name} {} entries={} loops={}",
        jit_mode::name(cap),
        runtime.tier_events().count(TierEvent::Entered),
        runtime.tier_events().count(TierEvent::OsrRun)
    );
}

#[test]
fn field_controls_agree_across_depths() {
    let choice = include_str!("../../../quench-bench/primitives/cd/choice.js");
    let optional = include_str!("../../../quench-bench/primitives/cd/optional.js");
    let nested = include_str!("../../../quench-bench/primitives/cd/nested.js");
    for cap in [DepthCap::NO_JIT, DepthCap::B_JIT, DepthCap::U_JIT] {
        xor_cases(cap, 2000, 998);
        check_wasm(
            cap,
            include_str!("../../../quench-bench/primitives/cd/choice.wat"),
            "capacity",
            &[(0, 1), (1, 0)],
        );
        check_wasm(
            cap,
            include_str!("../../../quench-bench/primitives/cd/xor.wat"),
            "reduce",
            &[
                (0, 0),
                (1, 1),
                (2, 3),
                (3, 0),
                (4, 4),
                (998, 999),
                (2000, 2000),
            ],
        );
        check("choice.js", choice, [1, 0], cap);
        check("optional.js", optional, [33, 37], cap);
        check("nested.js", nested, [36, 270], cap);
    }
}

fn check_wasm(cap: DepthCap, source: &str, export: &str, cases: &[(i32, i32)]) {
    let mode = jit_mode::install(cap);
    let module = quench_wasm::Engine::new().compile_wat(source).unwrap();
    let function = module.lower_shared_i32(export).unwrap();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(mode);
    for &(input, expected) in cases {
        assert_eq!(
            runtime.execute_wasm_i32(&function, &[input]).unwrap(),
            Some(expected)
        );
    }
}

// The three runtimes see the same endpoints. Only the host I/O is replaced
// by an assertion so a Node initialization failure cannot hide VM regressions.
fn xor_cases(cap: DepthCap, n: i32, alternate: i32) {
    use quench_lua::{compiler, stdlib::LuaHost};
    let mode = jit_mode::install(cap);
    let bounds = |source: &str| {
        source
            .replace("2000000", &n.to_string())
            .replace("999998", &alternate.to_string())
    };
    let js = bounds(include_str!("../../../quench-bench/primitives/cd/xor.js"));
    let lua = bounds(include_str!("../../../quench-bench/primitives/cd/xor.lua"));
    let wasm = include_str!("../../../quench-bench/primitives/cd/xor.wat");
    for (args, bound, expected) in [
        ("", 0, 0),
        ("'run'", n, n),
        ("'run','alt'", alternate, alternate + 1),
    ] {
        let src = format!(
            "let result; const process={{argv:['q','test',{args}]}};
            const console={{log(x){{result=x;}}}}; {js}
            if (result !== {expected}) throw new Error('xor: ' + result);"
        );
        let program = Engine::specialize(&src, "xor.js").unwrap();
        let mut runtime = Runtime::new(SystemHost);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        let js_loops = runtime.tier_events().count(TierEvent::OsrRun);
        let src = format!(
            "local arg={{{args}}} local result
            local function print(x) result=x end\n{lua}\nassert(result=={expected})"
        );
        let program = compiler::compile_chunk(src.as_bytes(), "xor.lua").unwrap();
        let mut runtime = Runtime::new_bare(LuaHost::new("xor.lua", Vec::new()));
        runtime.set_execution_mode(mode);
        runtime.execute_bare(std::rc::Rc::new(program)).unwrap();
        let lua_loops = runtime.tier_events().count(TierEvent::OsrRun);
        check_wasm(cap, wasm, "reduce", &[(bound, expected)]);
        eprintln!("xor {} JS/Lua/Wasm n={bound} result={expected} js_loops={js_loops} lua_loops={lua_loops}", jit_mode::name(cap));
    }
}

#[test]
#[ignore = "full-size CD reduction in every runtime mode"]
fn full_xor_across_depths() {
    for cap in [DepthCap::NO_JIT, DepthCap::B_JIT, DepthCap::U_JIT] {
        xor_cases(cap, 2000000, 999998);
    }
}
