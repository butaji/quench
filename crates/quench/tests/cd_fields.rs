#![cfg(all(feature = "source", feature = "wasm"))]
//! Exercise the CD field controls in the VM independently of Node bootstrap.
//! Only the argv and output observations are supplied by the test.
extern crate quench_layers;

use quench_runtime::{DepthCap, Engine, Runtime, SystemHost, TierEvent, jit_mode};

// install() changes the process cap, including for tests running on other threads.
fn across_depths(run: impl Fn(DepthCap)) {
    static MODES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = MODES.lock().unwrap_or_else(|e| e.into_inner());
    let previous = jit_mode::process();
    for cap in [DepthCap::NO_JIT, DepthCap::B_JIT, DepthCap::U_JIT] {
        run(cap);
    }
    jit_mode::set_process(previous);
}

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
    across_depths(|cap| {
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
    });
}

fn check_wasm(cap: DepthCap, source: &str, export: &str, cases: &[(i32, i32)]) -> (u64, u64) {
    let mode = jit_mode::install(cap);
    let module = quench_wasm::Engine::new().compile_wat(source).unwrap();
    use quench_runtime::WasmValue::I32;
    let module = module.lower_shared_module_for(mode).unwrap();
    let index = module
        .exports()
        .iter()
        .find(|e| e.name == export)
        .unwrap()
        .index;
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(mode);
    let instance = runtime.instantiate_wasm_module(&module).unwrap();
    for &(input, expected) in cases {
        assert_eq!(
            runtime
                .invoke_wasm(&instance, index, &[I32(input)])
                .unwrap(),
            Some(I32(expected))
        );
    }
    assert!(runtime.release_wasm(instance));
    lane_counts(runtime.tier_events())
}

fn lane_counts(events: &quench_runtime::TierEvents) -> (u64, u64) {
    (
        events.count(TierEvent::Entered),
        events.count(TierEvent::OsrRun),
    )
}

// The three runtimes see the same endpoints. Only the host I/O is replaced
// by an assertion so a Node initialization failure cannot hide VM regressions.
fn xor_cases(cap: DepthCap, n: i32, alternate: i32) {
    let bounds = |source: &str| {
        source
            .replace("2000000", &n.to_string())
            .replace("999998", &alternate.to_string())
    };
    let js = bounds(include_str!("../../../quench-bench/primitives/cd/xor.js"));
    let lua = bounds(include_str!("../../../quench-bench/primitives/cd/xor.lua"));
    let wasm = include_str!("../../../quench-bench/primitives/cd/xor.wat");
    let cases = [
        ("", 0, 0),
        ("'run'", n, n),
        ("'run','alt'", alternate, alternate + 1),
    ];
    check_reduction(cap, "xor", &js, &lua, wasm, &cases);
}

fn check_reduction(
    cap: DepthCap,
    name: &str,
    js: &str,
    lua: &str,
    wasm: &str,
    cases: &[(&str, i32, i32)],
) {
    use quench_lua::{compiler, stdlib::LuaHost};
    let mode = jit_mode::install(cap);
    for &(args, bound, expected) in cases {
        let src = format!(
            "let result; const process={{argv:['q','test',{args}]}};
            const console={{log(x){{result=x;}}}}; {js}
            if (result !== {expected}) throw new Error('{name}: ' + result);"
        );
        let program = Engine::specialize(&src, &format!("{name}.js")).unwrap();
        let mut runtime = Runtime::new(SystemHost);
        runtime.set_execution_mode(mode);
        runtime.execute(&program).unwrap();
        let js_counts = lane_counts(runtime.tier_events());
        let src = format!(
            "local arg={{{args}}} local result
            local function print(x) result=x end\n{lua}\nassert(result=={expected})"
        );
        let program = compiler::compile_chunk(src.as_bytes(), &format!("{name}.lua")).unwrap();
        let mut runtime = Runtime::new_bare(LuaHost::new(&format!("{name}.lua"), Vec::new()));
        runtime.set_execution_mode(mode);
        runtime.execute_bare(std::rc::Rc::new(program)).unwrap();
        let lua_counts = lane_counts(runtime.tier_events());
        let wasm_counts = check_wasm(cap, wasm, "reduce", &[(bound, expected)]);
        eprintln!(
            "{name} {} JS/Lua/Wasm n={bound} result={expected} (entries, OSR) JS={js_counts:?} Lua={lua_counts:?} Wasm={wasm_counts:?}",
            jit_mode::name(cap)
        );
    }
}

fn nested_cases(rounds: i32, cases: &[(&str, i32, i32)]) {
    let scale = |source: &str| source.replace("18000", &rounds.to_string());
    let js = scale(include_str!(
        "../../../quench-bench/primitives/cd/nested.js"
    ));
    let lua = scale(include_str!(
        "../../../quench-bench/primitives/cd/nested.lua"
    ));
    let wasm = include_str!("../../../quench-bench/primitives/cd/nested.wat");
    across_depths(|cap| check_reduction(cap, "nested", &js, &lua, wasm, cases));
}

#[test]
fn nested_receiver_across_depths() {
    nested_cases(
        37,
        &[
            ("", 3, 36),
            ("'run'", 9, 270),
            ("'run','empty'", 0, 0),
            ("'run','full','rounds'", 37, 4218),
        ],
    );
}

#[test]
#[ignore = "full-size nested CD callbacks in every runtime mode"]
fn full_nested_across_depths() {
    nested_cases(18000, &[("'run','full','rounds'", 18000, 972054000)]);
}

#[test]
#[ignore = "full-size CD reduction in every runtime mode"]
fn full_xor_across_depths() {
    across_depths(|cap| {
        xor_cases(cap, 2000000, 999998);
    });
}

/// Inspect the shared proof before any emitter runs. A receiver that has
/// another mutable field or an escaping alias must keep its identity.
#[test]
fn nested_payload_requires_exclusive_numeric_reads() {
    let js = include_str!("../../../quench-bench/primitives/cd/nested.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/nested.lua");
    let check = |js: &str, lua: &str, scalar| {
        use quench_runtime::staged::abstract_stage::Abstract;
        let mut host = Abstract::default();
        host.close_host(vec!["console".to_string(), "process".to_string()]);
        let program = Engine::specialize_module(js, "nested.mjs").unwrap();
        check_payload(host, &program, scalar);
        let host = quench_lua::stdlib::LuaHost::new("nested.lua", Vec::new());
        let program = quench_lua::compiler::compile_chunk(lua.as_bytes(), "nested.lua").unwrap();
        check_payload(Abstract::bare_host(&host, "_G"), &program, scalar);
    };
    check(js, lua, true);
    check(
        &js.replace("return a+b", "return a+a+b"),
        &lua.replace("return a+b", "return a+a+b"),
        true,
    );
    check(
        &js.replace("return total", "return receiver"),
        &lua.replace("return total", "return receiver"),
        false,
    );
    for write in ["receiver.limit=n+1", "receiver.other=n"] {
        let mutate =
            |text: &str| text.replace("receiver.limit=n", &format!("receiver.limit=n; {write}"));
        check(&mutate(js), &mutate(lua), false);
    }
}

fn check_payload(
    mut stage: quench_runtime::staged::abstract_stage::Abstract,
    program: &quench_runtime::ResidualProgram,
    scalar: bool,
) {
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot},
        abstract_program,
        program_set::ProgramSet,
    };
    let entry = AbstractFrame::entry(program.function(0), Slot::ANY);
    let set = ProgramSet::new(vec![program]).unwrap();
    let bodies = abstract_program::solve_set(&mut stage, &set, (0, entry));
    let mut rows = bodies
        .iter()
        .flatten()
        .flat_map(|body| body.before.iter().flatten());
    let kept = rows
        .clone()
        .any(|row| matches!(row.effect, Some(Effect::EmptyRecord(_))));
    assert_eq!(kept, !scalar);
    if scalar {
        assert!(rows.any(|row| matches!(row.effect,
            Some(Effect::Environment { write: true, value, .. })
            if value.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER))));
    }
}
