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
            &[([0], 1), ([1], 0)],
        );
        check_wasm(
            cap,
            include_str!("../../../quench-bench/primitives/cd/xor.wat"),
            "reduce",
            &[
                ([0], 0),
                ([1], 1),
                ([2], 3),
                ([3], 0),
                ([4], 4),
                ([998], 999),
                ([2000], 2000),
            ],
        );
        check("choice.js", choice, [1, 0], cap);
        check("optional.js", optional, [33, 37], cap);
        check("nested.js", nested, [36, 270], cap);
    });
}

#[test]
fn wasm_predicate_calls_across_depths() {
    let limits = [([0, 7], 0), ([9, 7], 7), ([9, 10], 1)];
    across_depths(|cap| {
        for source in [
            include_str!("../../../quench-bench/primitives/cd/guard.wat"),
            include_str!("../../../quench-bench/primitives/cd/field.wat"),
            include_str!("../../../quench-bench/primitives/cd/direct.wat"),
            include_str!("../../../quench-bench/primitives/cd/captured.wat"),
        ] {
            check_wasm(cap, source, "reduce", &limits);
        }
        let offsets = limits.map(|([n, limit], result)| ([n, 1000003 - limit], result));
        check_wasm(cap, include_str!("../../../quench-bench/primitives/cd/constant.wat"), "reduce", &offsets);
    });
}

fn check_wasm<const N: usize>(cap: DepthCap, source: &str, export: &str, cases: &[([i32; N], i32)]) -> u64 {
    let mode = jit_mode::install(cap);
    let buffer = wast::parser::ParseBuffer::new(source).unwrap();
    let mut wat: wast::Wat<'_> = wast::parser::parse(&buffer).unwrap();
    let bytes = wat.encode().unwrap();
    let module = quench_wasm::Engine::new().compile(&bytes).unwrap();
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
    // A short fixture must enter compiled code on the very first call.
    let native = mode == quench_runtime::ExecutionMode::Compiled;
    if native { runtime.compile_wasm_eagerly(); }
    let instance = runtime.instantiate_wasm_module(&module).unwrap();
    let before = runtime.tier_events().count(TierEvent::WasmReturned);
    for &(input, expected) in cases {
        assert_eq!(
            runtime
                .invoke_wasm(&instance, index, &input.map(I32))
                .unwrap(),
            Some(I32(expected))
        );
    }
    assert!(runtime.release_wasm(instance));
    let returned = runtime.tier_events().count(TierEvent::WasmReturned) - before;
    let expected = if native { cases.len() as u64 } else { 0 };
    assert_eq!(returned, expected, "{export} {} native returns", jit_mode::name(cap));
    returned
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
        let wasm_returns = check_wasm(cap, wasm, "reduce", &[([bound], expected)]);
        eprintln!(
            "{name} {} JS/Lua/Wasm n={bound} result={expected} (entries, OSR) JS={js_counts:?} Lua={lua_counts:?} Wasm native returns={wasm_returns}",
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
    let check = |js: &str, lua: &str, scalar, sum| {
        use quench_runtime::staged::abstract_stage::Abstract;
        let mut host = Abstract::default();
        host.close_host(vec!["console".to_string(), "process".to_string()]);
        let program = Engine::specialize_module(js, "nested.mjs").unwrap();
        check_payload(host, &program, scalar, sum);
        let host = quench_lua::stdlib::LuaHost::new("nested.lua", Vec::new());
        let program = quench_lua::compiler::compile_chunk(lua.as_bytes(), "nested.lua").unwrap();
        check_payload(Abstract::bare_host(&host, "_G"), &program, scalar, sum);
    };
    check(js, lua, true, true);
    check(
        &js.replace("return a+b", "return a+a+b"),
        &lua.replace("return a+b", "return a+a+b"),
        true,
        false,
    );
    check(
        &js.replace("return total", "return receiver"),
        &lua.replace("return total", "return receiver"),
        false,
        false,
    );
    for write in ["receiver.limit=n+1", "receiver.other=n"] {
        let mutate =
            |text: &str| text.replace("receiver.limit=n", &format!("receiver.limit=n; {write}"));
        check(&mutate(js), &mutate(lua), false, false);
    }
}

fn check_payload(
    mut stage: quench_runtime::staged::abstract_stage::Abstract,
    program: &quench_runtime::ResidualProgram,
    scalar: bool,
    sum: bool,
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
    let composed = rows.clone().any(|row| matches!(row.effect, Some(Effect::Sum(_))));
    assert_eq!(composed, sum);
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

/// A copied guard, a varying bound and an inner loop must all retain
/// their integer facts through the call and back to the output row.
#[test]
fn nested_sum_requires_integer_steps_and_a_bounded_result() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    let js = include_str!("../../../quench-bench/primitives/cd/nested.js");
    assert_eq!(output_number(js), NumberHeld::Int32);
    for (from, to) in [
        ("return a+b", "return a+b+0.5"),
        ("18000", "30000"),
        ("receiver.limit=n", "receiver.limit=n+0.25"),
    ] {
        let variant = js.replace(from, to);
        assert_ne!(js, variant);
        assert_eq!(output_number(&variant), NumberHeld::Float64, "{to}");
    }
}

fn solve_js(
    set: &quench_runtime::staged::program_set::ProgramSet<'_>,
) -> Vec<Option<quench_runtime::staged::abstract_flow::Solved>> {
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot},
        abstract_program,
        abstract_stage::Abstract,
    };
    let (program, local) = set.function(0);
    let mut stage = Abstract::default();
    stage.close_host(vec!["console".to_string(), "process".to_string()]);
    let entry = AbstractFrame::entry(program.function(local as usize), Slot::ANY);
    abstract_program::solve_set(&mut stage, set, (0, entry))
}

fn output_number(js: &str) -> quench_runtime::staged::closed_numbers::NumberHeld {
    use quench_runtime::staged::{
        Invocation,
        abstract_frame::Effect,
        program_set::ProgramSet,
    };
    let program = Engine::specialize_module(js, "nested.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let bodies = solve_js(&set);
    let rows = &bodies[0].as_ref().unwrap().before;
    for (ins, row) in program.function(0).instructions().zip(rows) {
        let Some(row) = row else { continue };
        if matches!(row.effect, Some(Effect::Line)) {
            let call = Invocation::of(ins, set.context(0)).unwrap();
            let value = call
                .arguments
                .registers(&program.method_arguments)
                .next()
                .unwrap();
            return row.slots[value.index()].number_held().unwrap();
        }
    }
    panic!("missing output row")
}

#[test]
fn comparing_a_saved_integer_cannot_narrow_a_reassigned_source() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    let js = "let n=process.argv[2]?1:3;
        let saved=n;
        if(process.argv[3]) n=2147483647;
        console.log(saved<=2?n+1:0);";
    assert_eq!(output_number(js), NumberHeld::Float64);
}

#[test]
fn only_private_immutable_argument_reads_can_move_to_entry() {
    let js = include_str!("../../../quench-bench/primitives/cd/nested.js");
    assert_eq!(entry_arguments(js), [2, 3, 4]);
    let mutated = format!("process.argv[3] = '';\n{js}");
    assert!(entry_arguments(&mutated).is_empty());
    // A dynamic key cannot be replaced with the first value of the loop index.
    let dynamic = js.replace("process.argv[3]", "process.argv[n]");
    assert!(!entry_arguments(&dynamic).contains(&3));
}

fn entry_arguments(js: &str) -> Vec<u32> {
    use quench_runtime::staged::{
        abstract_frame::Effect,
        program_set::ProgramSet,
        proofs::Input,
    };
    let program = Engine::specialize_module(js, "input.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let bodies = solve_js(&set);
    let body = bodies[0].as_ref().unwrap();
    let mut indices = Vec::new();
    for (pc, row) in body.before.iter().enumerate() {
        if let Some(Effect::Input(Input::FixedArgument(index))) =
            row.as_ref().and_then(|r| r.effect)
        {
            assert!(!(1..=pc).any(|i| body.leaders.contains(i)));
            indices.push(index);
        }
    }
    indices.sort_unstable();
    indices
}

#[test]
fn exact_integer_results_compose_through_callback_arguments() {
    let js = include_str!("../../../quench-bench/primitives/cd/nested.js");
    assert_eq!(forwarded_arguments(js), 2);
    let changed = js.replace("return f(x);", "return f(x+1);");
    assert_eq!(forwarded_arguments(&changed), 0);
    for value in ["i+0.5", "i*0.0*-1", "i+2147483647"] {
        let variant = js.replace("return i+1;", &format!("return {value};"));
        assert_ne!(js, variant);
        assert_eq!(forwarded_arguments(&variant), 0, "{value}");
    }
}

fn forwarded_arguments(js: &str) -> usize {
    use quench_runtime::staged::{
        Invocation,
        abstract_frame::Effect,
        program_set::ProgramSet,
    };
    let program = Engine::specialize_module(js, "forward.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let bodies = solve_js(&set);
    let mut forwarded = 0;
    for body in bodies.iter().flatten() {
        let code = program.function(body.source as usize).instructions();
        for (ins, row) in code.zip(&body.before) {
            let Some(row) = row else { continue };
            let (Some(Effect::Direct(_)), Some(args)) = (row.effect, row.arguments) else {
                continue;
            };
            let site = Invocation::of(ins, set.context(body.source)).unwrap();
            if !site.returns && site.arguments.count() == 2 && args.count() == 1 {
                let mut original = site.arguments.registers(&program.method_arguments);
                assert_eq!(
                    args.registers(&program.method_arguments).next(),
                    original.nth(1)
                );
                forwarded += 1;
            }
        }
    }
    forwarded
}

#[test]
fn vector_own_field_shadows_default_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_own.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_own.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_own.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 18000), ("'run','alt'", 9, 9)];
    let js_zero = js.replace("first_idx = 1", "first_idx = 0");
    let lua_zero = lua.replace("first_idx = 1", "first_idx = 0");
    let wasm_zero = wasm.replace("(i32.const 8) (i32.const 1)", "(i32.const 8) (i32.const 0)");
    across_depths(|cap| {
        check_reduction(cap, "vector_own", js, lua, wasm, &cases);
        check_reduction(cap, "vector_zero", &js_zero, &lua_zero, &wasm_zero, &[("'run','alt'", 9, 0)]);
    });
}

/// The implicit prototype and the fresh instance have distinct observers.
#[test]
fn constructor_and_default_require_independent_proofs() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_own.js");
    for (change, replacement, call, store) in [
        ("this.first_idx = 1;", "this.first_idx = 1;", false, false),
        ("Vector.prototype.first_idx = 79;", "Vector.prototype.first_idx = 79; Object.freeze(Vector.prototype);", true, true),
        ("Vector.prototype.first_idx = 79;", "Vector.prototype.first_idx = 79; Vector.prototype[process.argv[2]] = 21;", true, true),
        ("Vector.prototype.first_idx = 79;", "Object.defineProperty(Vector.prototype, 'first_idx', {set(x){console.log(x)}});", true, false),
        ("console.log(total)", "console.log(Vector.prototype.first_idx)", false, true),
        ("console.log(total)", "console.log(Vector.prototype[process.argv[2]])", false, true),
        ("this.last_idx = 1;", "if (process.argv[2]) throw 42;", true, false),
        ("this.first_idx = 1;", "", true, true),
        ("this.first_idx = 1;", "this.first_idx = 0;", false, false),
        ("this.last_idx = 1;", "console.log(3);", true, false),
        ("this.last_idx = 1;", "return {first_idx: 23};", true, false),
        ("total += v.first_idx;", "total += v.first_idx; console.log(v === Vector);", true, false),
    ] {
        let source = js.replace(change, replacement);
        let program = Engine::specialize_module(&source, "vector.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let root = bodies[0].as_ref().unwrap();
        let rows = root.before.iter().flatten().filter_map(|row| row.effect);
        let direct = rows.clone().any(|e| matches!(e, Effect::Direct(_)));
        let writes = rows.clone().any(|e| matches!(e, Effect::Field {
            access: quench_runtime::staged::abstract_frame::Access::Store(_), ..
        }));
        assert_eq!((direct, writes), (call, store), "{source}");
    }
}

#[test]
fn vector_storage_nested_read_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_storage.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_storage.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_storage.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 18000), ("'run','alt'", 9, 9)];
    across_depths(|cap| {
        check_reduction(cap, "vector_storage", js, lua, wasm, &cases);
        let js = js.replace("new Vector(1)", "new Vector(7)");
        let lua = lua.replace("Vector.new(1)", "Vector.new(7)");
        let wasm = wasm.replace("call $new (i32.const 1)", "call $new (i32.const 7)");
        check_reduction(cap, "storage_size", &js, &lua, &wasm, &[("'run','alt'", 9, 63)]);
    });
}

#[test]
fn nested_reads_preserve_effects_and_identity() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_storage.js");
    for (change, replacement, retained) in [
        ("new Vector(1)", "new Vector(7)", false),
        ("new Vector(1)", "new Vector(0)", true),
        ("return {n};", "console.log(n); return {n};", true),
        ("return {n};", "throw n;", true),
        ("total +=", "a.storage.n = 3; total +=", true),
        ("total +=", "console.log(a.storage === a); total +=", true),
    ] {
        let source = js.replace(change, replacement);
        let program = Engine::specialize_module(&source, "storage.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let root = bodies[0].as_ref().unwrap();
        let direct = root.before.iter().flatten().any(|r| matches!(r.effect, Some(Effect::Direct(_))));
        assert_eq!(direct, retained, "{source}");
    }
}

#[test]
fn empty_storage_guard_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_empty.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_empty.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_empty.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 18000), ("'run','alt'", 9, 9)];
    across_depths(|cap| {
        check_reduction(cap, "vector_empty", js, lua, wasm, &cases);
        let js = js.replace("this.storage = undefined", "this.storage = null");
        let lua = lua.replace("{first_idx = 79}", "{first_idx = 79, storage = 7}");
        let wasm = wasm.replace("(i32.const 4) (i32.const 0)", "(i32.const 4) (i32.const 7)");
        check_reduction(cap, "present", &js, &lua, &wasm, &[("'run','alt'", 9, 0)]);
    });
}

#[test]
fn nullish_equality_preserves_kinds_and_negation() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    for (left, right, op, equal) in [
        ("undefined", "undefined", "===", true),
        ("null", "null", "===", true),
        ("null", "undefined", "===", false),
        ("undefined", "null", "!==", true),
        ("undefined", "null", "==", true),
        ("null", "undefined", "!=", false),
    ] {
        let js = format!("let a={left}, b={right}; if(a {op} b) console.log(1); else console.log(2);");
        let program = Engine::specialize_module(&js, "absence.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let root = bodies[0].as_ref().unwrap();
        let branches = root.before.iter().flatten().filter_map(|r| match r.effect {
            Some(Effect::Branch(taken)) => Some(taken),
            _ => None,
        });
        assert_eq!(branches.collect::<Vec<_>>(), [!equal], "{js}");
    }
}

#[test]
fn assigned_capacity_across_depths() {
    let fixtures = [
        ("vector_assign", include_str!("../../../quench-bench/primitives/cd/vector_assign.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_assign.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_assign.wat")),
        ("vector_init", include_str!("../../../quench-bench/primitives/cd/vector_init.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_init.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_init.wat")),
        ("vector_method", include_str!("../../../quench-bench/primitives/cd/vector_method.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_method.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_method.wat")),
        ("vector_lazy_init", include_str!("../../../quench-bench/primitives/cd/vector_lazy_init.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_lazy_init.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_lazy_init.wat")),
        ("vector_child_load", include_str!("../../../quench-bench/primitives/cd/vector_child_load.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_load.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_load.wat")),
    ];
    let cases = [("", 0, 0), ("'run'", 18000, 180000), ("'run','alt'", 9, 90)];
    across_depths(|cap| for (name, js, lua, wasm) in fixtures {
        check_reduction(cap, name, js, lua, wasm, &cases);
        let js = js.replace("10", "20");
        let lua = lua.replace("10", "20");
        let wasm = wasm.replace("(i32.const 10)", "(i32.const 20)");
        check_reduction(cap, "capacity", &js, &lua, &wasm, &[("'run','alt'", 9, 180)]);
    });
}

#[test]
fn assignment_requires_a_private_store_and_quiet_producers() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_assign.js");
    for (needle, replacement, retained, expected) in [
        ("allocArray(10)", "allocArray(20)", false, Some(20)),
        ("return {n};", "console.log(n); return {n};", true, None),
        ("return {n};", "throw n;", true, None),
        ("total +=", "let alias = v; alias.storage = undefined; total +=", true, None),
        ("total +=", "let alias = v; alias.storage = {n:11}; total +=", true, Some(11)),
        ("total +=", "console.log(v.storage === v); total +=", true, None),
        ("total +=", "v.storage.n = 7; total +=", true, None),
        ("const n =", "Object.defineProperty(Vector.prototype, 'storage', {set(x){console.log(x)}}); const n =", true, None),
    ] {
        let source = js.replace(needle, replacement);
        let program = Engine::specialize_module(&source, "assignment.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let root = bodies[0].as_ref().unwrap();
        let direct = root.before.iter().flatten().any(|r| matches!(r.effect, Some(Effect::Direct(_))));
        assert_eq!(direct, retained, "{source}");
        let folded = |value| root.before.iter().flatten()
            .any(|r| matches!(r.effect, Some(Effect::Constant(n)) if n.as_int() == Some(value)));
        if let Some(value) = expected { assert!(folded(value), "{source}"); }
        if needle == "total +=" { assert!(!folded(10), "{source}"); }
    }
}

#[test]
fn guarded_assignment_needs_a_definite_initial_value() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_init.js");
    for (needle, replacement, folded) in [
        ("first_idx = 1", "first_idx = 3", true),
        ("this.storage = undefined", "this.storage = {n:7}", false),
        ("v.storage === undefined", "i === 1", false),
        ("total +=", "v.storage.n = 7; total +=", false),
    ] {
        let source = js.replace("(10)", "(20)").replace(needle, replacement);
        let program = Engine::specialize_module(&source, "guarded.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let entry = bodies[0].as_ref().unwrap();
        let capacity = entry.before.iter().flatten()
            .any(|r| matches!(r.effect, Some(Effect::Constant(n)) if n.as_int() == Some(20)));
        assert_eq!(capacity, folded, "{source}");
    }
}

#[test]
fn method_write_requires_a_private_receiver_and_no_other_effects() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let literal = include_str!("../../../quench-bench/primitives/cd/vector_lazy_init.js");
    let local = literal.replace("if (this.storage", "const size = 10; if (this.storage").replace("n: 10", "n: size");
    for js in [
        include_str!("../../../quench-bench/primitives/cd/vector_method.js"),
        literal, &local,
    ] {
        for (needle, replacement, folded) in [
            ("first_idx = 1", "first_idx = 3", true),
            ("v.init();", "v.init(); v.init();", false),
            ("v.init();", "v.init(); console.log(v.storage);", false),
            ("v.init();", "v.init(); v.storage.n = 7;", false),
            ("this.storage = undefined", "this.storage = {n:7}", false),
            ("if (this.storage", "console.log(1); if (this.storage", false),
            ("if (this.storage", "throw 3; if (this.storage", false),
        ] {
            let source = js.replace("10", "20").replace(needle, replacement);
            let program = Engine::specialize_module(&source, "method.mjs").unwrap();
            let set = ProgramSet::new(vec![&program]).unwrap();
            let bodies = solve_js(&set);
            let entry = bodies[0].as_ref().unwrap();
            let effects = || entry.before.iter().flatten().filter_map(|r| r.effect);
            assert_eq!(effects().any(|e| matches!(e, Effect::Direct(_))), !folded, "{source}");
            assert_eq!(effects().any(|e| matches!(e, Effect::Constant(n) if n.as_int() == Some(20))), folded, "{source}");
        }
    }
}

#[test]
fn vector_increment_across_depths() {
    let fixtures = [
        ("vector_increment", include_str!("../../../quench-bench/primitives/cd/vector_increment.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_increment.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_increment.wat")),
        ("vector_step", include_str!("../../../quench-bench/primitives/cd/vector_step.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_step.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_step.wat")),
        ("vector_last", include_str!("../../../quench-bench/primitives/cd/vector_last.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_last.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_last.wat")),
        ("vector_sibling", include_str!("../../../quench-bench/primitives/cd/vector_sibling.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_sibling.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_sibling.wat")),
        ("vector_sibling_step", include_str!("../../../quench-bench/primitives/cd/vector_sibling_step.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_sibling_step.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_sibling_step.wat")),
        ("vector_alloc_step", include_str!("../../../quench-bench/primitives/cd/vector_alloc_step.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_alloc_step.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_alloc_step.wat")),
        ("vector_alloc_write", include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.wat")),
    ];
    let cases = [("", 0, 0), ("'run'", 18000, 36000), ("'run','alt'", 9, 18)];
    across_depths(|cap| for (name, js, lua, wasm) in fixtures {
        check_reduction(cap, name, js, lua, wasm, &cases);
        let vary = |s: &str| s.replace("last_idx = 1", "last_idx = 7").replace("last_idx + 1", "last_idx + 3")
            .replace("last_idx = 2", "last_idx = 10");
        let changed = wasm.replace("(i32.const 4) (i32.const 1)", "(i32.const 4) (i32.const 7)")
            .replace("(i32.const 8)) (i32.const 2)", "(i32.const 8)) (i32.const 10)")
            .replace("(i32.const 12) (i32.const 1)", "(i32.const 12) (i32.const 7)")
            .replace("(i32.const 8))) (i32.const 1)", "(i32.const 8))) (i32.const 3)")
            .replace("(i32.const 4))) (i32.const 1)", "(i32.const 4))) (i32.const 3)")
            .replace("(i32.const 0))) (i32.const 1)", "(i32.const 0))) (i32.const 3)")
            .replace("(i32.load (local.get $v)) (i32.const 1)", "(i32.load (local.get $v)) (i32.const 3)");
        check_reduction(cap, "changed_increment", &vary(js), &vary(lua), &changed, &[("'run','alt'", 9, 90)]);
    });
}

#[test]
fn scalar_replacement_requires_a_private_increment() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_increment.js");
    check_private_increment(js);
    let method = include_str!("../../../quench-bench/primitives/cd/vector_step.js");
    check_private_increment(method);
    let last = include_str!("../../../quench-bench/primitives/cd/vector_last.js");
    check_private_increment(last);
    let observed = last.replace("last_idx + 1", "last_idx + 5").replace("v.last_idx", "v.last_idx; console.log(v.storage)");
    check_increment_source(observed, true);
    let changed = method.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.replace("v.step();", "v.step(); v.step();"), true);
    check_increment_source(changed.replace("this.last_idx = this.", "console.log(1); this.last_idx = this."), true);
}

#[test]
fn private_method_writes_select_the_last_definition_of_the_observed_field() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_sibling.js");
    let changed = src.replace("last_idx = 2", "last_idx = 6");
    check_private_increment(&changed);
    check_increment_source(changed.replace("this.last_idx = 6", "this.last_idx = 4; this.last_idx = 6"), false);
    check_increment_source(changed.replace("this.last_idx = 6", "this.last_idx = 6; this.first_idx = 4"), false);
    check_increment_source(changed.replace("this.last_idx = 6", "console.log(1); this.last_idx = 6"), true);
    check_increment_source(changed.replace("v.last_idx", "(v.last_idx + v.storage.n)"), false);
    check_increment_source(src.replace("v.last_idx", "v.storage.n").replace("10", "6"), false);
}

#[test]
fn sibling_writes_preserve_only_untouched_receiver_fields() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_sibling_step.js");
    check_private_increment(src);
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    let write = "this.last_idx = this.last_idx";
    check_increment_source(changed.replace(write, "this.first_idx = 3; this.last_idx = this.last_idx"), false);
    check_increment_source(changed.replace(write, "this.last_idx = 3; this.last_idx = this.last_idx"), true);
    check_increment_source(changed.replace(write, "console.log(1); this.last_idx = this.last_idx"), true);
}

#[test]
fn private_reads_commit_only_after_the_last_use_is_proven() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_pair.js");
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace("v.last_idx + v.storage.n", "v.storage.n + v.last_idx"), false);
    check_increment_source(changed.replace("v.init();", "v.init(); const alias = v; alias.last_idx = 7;"), true);
    check_increment_source(changed.replace("v.init();", "v.init(); v.storage.n = 9;"), true);
    check_increment_source(changed.replace("v.storage.n", "v.storage.absent"), true);
}

#[test]
fn receiver_and_child_reads_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_pair.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_pair.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_pair.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 216000), ("'run','alt'", 9, 108)];
    across_depths(|cap| {
        check_reduction(cap, "vector_pair", js, lua, wasm, &cases);
        let vary = |s: &str| s.replace("last_idx + 1", "last_idx + 5").replace("10}", "17}");
        let changed = wasm.replace("(i32.const 10)", "(i32.const 17)")
            .replace("(i32.const 8))) (i32.const 1)", "(i32.const 8))) (i32.const 5)");
        check_reduction(cap, "changed_pair", &vary(js), &vary(lua), &changed, &[("'run','alt'", 9, 207)]);
    });
}

#[test]
fn assigned_child_reads_require_a_reaching_private_definition() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_load.js");
    let changed = src.replace("10}", "6}");
    let read = "this.last_idx = this.storage.n";
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace(read, &format!("this.first_idx = 4; {read}")), false);
    check_increment_source(src.replace(read, &format!("this.storage = {{n: 6}}; {read}")), false);
    check_increment_source(changed.replace(read, &format!("console.log(1); {read}")), true);
    check_increment_source(changed.replace(read, &format!("this.storage.n = 3; {read}")), true);
    check_increment_source(changed.replace("storage.n", "storage.missing"), true);
}

/// All three observations use the same receiver and input relation.
fn check_lookup(name: &str, js: &str, lua: &str, wasm: &str, field: i32) {
    let cases = [("", 0), ("'run'", 18000), ("'run','alt'", 9)]
        .map(|(args, n)| (args, n, n + field));
    across_depths(|cap| check_reduction(cap, name, js, lua, wasm, &cases));
}

macro_rules! lookup {
    ($name:literal, $field:expr) => {
        check_lookup(
            $name,
            include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".js")),
            include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".lua")),
            include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".wat")),
            $field,
        )
    };
}

#[test]
fn vector_lookup_across_depths() {
    lookup!("vector_lookup", 2);
}

#[test]
fn vector_lookup_index_across_depths() {
    lookup!("vector_lookup_index", 7);
}

#[test]
fn wasm_local_loop_preserves_stack_counter_and_exit() {
    use quench_runtime::bytecode::for_each_instruction_successor;
    // The sum and final counter both escape. A back edge discards surplus
    // operands, and the outer branch skips everything after the inner end.
    let source = r#"(module
        (func (export "reduce") (param $n i32) (result i32)
            (local $i i32) (local $sum i32)
            (local.set $i (i32.const 1))
            (block $done
                (loop $again
                    (br_if $done (i32.gt_s (local.get $i) (i32.const 3)))
                    (local.set $sum (i32.add (local.get $sum) (local.get $i)))
                    (local.set $i (i32.add (local.get $i) (i32.const 1)))
                    (br $again)))
            (i32.add (local.get $i) (local.get $sum))))"#;
    for (wat, expected, back_edge) in [
        (source.to_owned(), 10, false),
        (source.replace("const 3", "const 0"), 1, false),
        (source.replace("const 3", "const 5"), 21, true),
        (source.replacen("const 1", "const 2147483647", 1)
            .replace("gt_s", "lt_s").replace("const 3", "const 0"), -1, false),
        (source.replacen("const 1", "const 3", 1)
            .replace("gt_s", "lt_s").replace("get $i) (i32.const 3", "get $i) (i32.const 1")
            .replace("i32.add (local.get $i) (i32.const 1", "i32.sub (local.get $i) (i32.const 1"), 6, false),
        (source.replace("const 3", "const 2").replace("gt_s", "ge_u"), 3, false),
        (source.replace("(i32.const 3)", "(local.get $n)"), 10, true),
        (source.replace("(br $again)", "(i32.const 9) (br $again)"), 10, true),
        (source.replace("(br $again))", "(br $again)) (local.set $sum (i32.const 9))"), 10, true),
        (source.replace("(local.set $sum", "(local.set $i (i32.const 3)) (local.set $sum"), 7, true),
    ] {
        let buffer = wast::parser::ParseBuffer::new(&wat).unwrap();
        let mut text = wast::parser::parse::<wast::Wat>(&buffer).unwrap();
        let bytes = text.encode().unwrap();
        let module = quench_wasm::Engine::new().compile(&bytes).unwrap();
        let lowered = module.lower_shared_module().unwrap();
        let mut found = false;
        for (pc, ins) in lowered.residual().function(0).instructions().enumerate() {
            for_each_instruction_successor(pc, ins, |next| found |= next <= pc);
        }
        assert_eq!(found, back_edge, "{wat}");
        across_depths(|cap| { check_wasm(cap, &wat, "reduce", &[([3], expected)]); });
    }
}

macro_rules! check_first_index {
    ($name:literal, $offset:expr, $shifted:expr) => {{
        lookup!($name, $offset);
        let js = include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".js"));
        let lua = include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".lua"));
        let wasm = include_str!(concat!("../../../quench-bench/primitives/cd/", $name, ".wat"));
        check_lookup(
            concat!($name, "_shift"),
            &js.replace("first_idx: 1", "first_idx: -8"),
            &lua.replace("first_idx = 1", "first_idx = -8"),
            &wasm.replace("(i32.store (i32.const 8) (i32.const 1))", "(i32.store (i32.const 8) (i32.const -8))"),
            $shifted,
        );
    }};
}

#[test]
fn vector_literal_across_depths() {
    check_first_index!("vector_literal", 1, -8);
}

#[test]
fn vector_size_across_depths() {
    check_first_index!("vector_size", 0, 9);
}

#[test]
fn vector_size_method_across_depths() {
    check_first_index!("vector_size_method", 0, 9);
}

#[test]
fn vector_size_update_across_depths() {
    check_first_index!("vector_size_update", 7, 16);
}

#[test]
fn vector_size_loop_across_depths() {
    check_first_index!("vector_size_loop", 0, 9);
}

#[test]
fn vector_size_call_across_depths() {
    check_first_index!("vector_size_call", 0, 9);
}

#[test]
fn vector_size_alloc_across_depths() {
    check_first_index!("vector_size_alloc", 0, 9);
    check_observers(
        include_str!("../../../quench-bench/primitives/cd/vector_size_alloc.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_size_alloc.lua"),
        quench_runtime::bytecode::Op::GetField,
    );
}

#[test]
fn vector_size_child_across_depths() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_size_child.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_size_child.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_size_child.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 18007), ("'run','alt'", 9, 16)];
    across_depths(|cap| check_reduction(cap, "vector_size_child", js, lua, wasm, &cases));

    // Coverage is specific to a receiver, a field and a nonempty path.
    for (from, to, forwarded) in [
        ("n: 7", "n: 13", true),
        ("n > 0", "n >= 0", false),
        ("i = 1", "i = 10", false),
        ("v.storage.n +", "v.storage.n + v.storage.n +", false),
        ("this.last_idx =", "this.storage = {n: 13}; this.last_idx =", false),
        ("this.last_idx =", "this.storage.n = 13; this.last_idx =", false),
    ] {
        let text = js.replace(from, to);
        assert_ne!(text, js);
        let program = Engine::specialize_module(&text, "observe.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let method = solved[1].as_ref().unwrap();
        let effect = method.before[0].as_ref().unwrap().effect;
        assert_eq!(matches!(effect, Some(Effect::Virtual)), forwarded, "{text}");
    }
}

#[test]
fn vector_size_store_across_depths() {
    check_first_index!("vector_size_store", 0, 9);
}

#[test]
fn vector_size_index_across_depths() {
    check_first_index!("vector_size_index", 0, 9);
    // The byte at the ninth destination changes exactly on visit nine.
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_size_index.wat")
        .replace("(call $size (local.get $v))", "(i32.load8_u offset=25 (local.get $v))");
    across_depths(|cap| {
        check_wasm(cap, &wasm, "reduce", &[([0], 0), ([8], 0), ([9], 7), ([18000], 7)]);
    });
}

#[test]
fn vector_size_readback_across_depths() {
    check_first_index!("vector_size_readback", 0, 9);
    check_store_observers(
        include_str!("../../../quench-bench/primitives/cd/vector_size_readback.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_size_readback.lua"),
    );
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let source = include_str!("../../../quench-bench/primitives/cd/vector_size_readback.js");
    let mismatch = source.replace("+ this.storage[this.last_idx]", "+ this.storage[this.first_idx]");
    for (text, forwarded) in [(source, true), (mismatch.as_str(), false)] {
        let program = Engine::specialize_module(text, "readback.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let body = solved[1].as_ref().unwrap();
        let pc = program.function(1).instructions()
            .position(|ins| ins.op() == quench_runtime::bytecode::Op::GetIndex).unwrap();
        let effect = body.before[pc].as_ref().and_then(|r| r.effect);
        assert_eq!(matches!(effect, Some(Effect::Constant(_))), forwarded, "{effect:?}");
    }
}

#[test]
fn counted_field_uses_the_seed_and_signed_stride() {
    for (source, function) in [
        (include_str!("../../../quench-bench/primitives/cd/vector_size_loop.lua"), 0),
        (include_str!("../../../quench-bench/primitives/cd/vector_size_call.lua"), 1),
        (include_str!("../../../quench-bench/primitives/cd/vector_size_store.lua"), 1),
        (include_str!("../../../quench-bench/primitives/cd/vector_size_alloc.lua"), 1),
        (include_str!("../../../quench-bench/primitives/cd/vector_size_index.lua"), 1),
    ] {
        check_counted_field(source, function);
    }
}

fn check_counted_field(source: &str, function: usize) {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract, program_set::ProgramSet,
    };
    for (text, expected) in [
        (source.to_owned(), Some((1, 18000))),
        (source.replace("last_idx = 1", "last_idx = 11").replace("last_idx + 1", "last_idx - 3"),
            Some((-53986, 11))),
        (source.replace("last_idx + 1", "last_idx + 200000"), None),
    ] {
        let program = compiler::compile_chunk(text.as_bytes(), "loop.lua").unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("loop.lua", Vec::new()), "_G");
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let root = solved[function].as_ref().unwrap();
        let (pc, add) = program.function(function).instructions().enumerate()
            .find(|(_, ins)| ins.op() == Op::Binary).unwrap();
        let input = add.operand_b().register_index().unwrap();
        let ty = root.before[pc].as_ref().unwrap().slots[input.index()].ty;
        assert_eq!(ty.int_range().filter(|r| r.fits_int32()).map(|r| (r.min, r.max)), expected);
    }
}

#[test]
fn counted_field_on_this_requires_a_stable_compared_loop() {
    for source in [
        include_str!("../../../quench-bench/primitives/cd/vector_size_call.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_size_store.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_size_alloc.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_size_index.js"),
    ] {
        check_compared_field(source);
    }
}

#[test]
fn vector_size_store_preserves_observed_elements() {
    for (js, lua) in [
        (include_str!("../../../quench-bench/primitives/cd/vector_size_store.js"),
         include_str!("../../../quench-bench/primitives/cd/vector_size_store.lua")),
        (include_str!("../../../quench-bench/primitives/cd/vector_size_index.js"),
         include_str!("../../../quench-bench/primitives/cd/vector_size_index.lua")),
    ] {
        check_store_observers(js, lua);
    }
}

fn check_store_observers(js: &str, lua: &str) {
    check_observers(js, lua, quench_runtime::bytecode::Op::SetIndex);
}

fn check_observers(js: &str, lua: &str, operation: quench_runtime::bytecode::Op) {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract, program_set::ProgramSet,
    };
    for (output, discarded) in [
        (None, true),
        (Some("v.storage[1]"), false),
        (Some("v.storage[n]"), false),
    ] {
        let js = js.replace("v.size()", output.unwrap_or("v.size()"));
        let lua = lua.replace("v:size()", output.unwrap_or("v:size()"));
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js, "storage.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.as_bytes(), "storage.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("storage.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let method = solved[1].as_ref().unwrap();
            let pc = program.function(1).instructions().position(|i| i.op() == operation).unwrap();
            let effect = method.before[pc].as_ref().unwrap().effect;
            assert_eq!(matches!(effect, Some(Effect::Virtual)), discarded, "{output:?} {effect:?}");
        }
    }
}

fn check_compared_field(source: &str) {
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract, program_set::ProgramSet,
    };
    for (text, expected) in [
        (source.to_owned(), Some((1, 18000))),
        (source.replace("i <= n", "i < n").replace("i = 1", "i = 3"), Some((1, 17997))),
        (source.replace("last_idx: 1", "last_idx: 11").replace("last_idx + 1", "last_idx - 3"),
            Some((-53986, 11))),
        (source.replace("last_idx + 1", "last_idx + 200000"), None),
        (source.replace("v.advance();", "v.advance(); v.advance();"), None),
        (source.replace("for (let", "v.last_idx = 29; for (let"), None),
    ] {
        let program = Engine::specialize_module(&text, "counter.mjs").unwrap();
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let method = solved[1].as_ref().unwrap();
        let (pc, add) = program.function(1).instructions().enumerate()
            .find(|(_, ins)| ins.op() == Op::Binary).unwrap();
        let input = add.operand_b().register_index().unwrap();
        let ty = method.before[pc].as_ref().unwrap().slots[input.index()].ty;
        assert_eq!(ty.int_range().filter(|r| r.fits_int32()).map(|r| (r.min, r.max)), expected, "{text}");
    }
}

#[test]
fn vector_size_update_carries_the_written_range() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract, program_set::ProgramSet,
    };

    let js = Engine::specialize_module(
        include_str!("../../../quench-bench/primitives/cd/vector_size_update.js"), "update.mjs",
    ).unwrap();
    let lua = compiler::compile_chunk(
        include_bytes!("../../../quench-bench/primitives/cd/vector_size_update.lua"), "update.lua",
    ).unwrap();
    let mut host = Abstract::default();
    host.close_host(vec!["console".to_owned(), "process".to_owned()]);
    for (program, mut stage) in [
        (&js, host),
        (&lua, Abstract::bare_host(&LuaHost::new("update.lua", Vec::new()), "_G")),
    ] {
        let set = ProgramSet::new(vec![program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, program, set.context(0), (0, entry));
        let root = solved[0].as_ref().unwrap();
        // The second addition reads the first store, before its own
        // result is joined into the allocation site's field.
        let (pc, add) = program.function(0).instructions().enumerate()
            .filter(|(_, ins)| ins.op() == Op::Binary).nth(1).unwrap();
        let input = add.operand_b().register_index().unwrap();
        let range = root.before[pc].as_ref().unwrap().slots[input.index()].ty.int_range().unwrap();
        assert_eq!((range.min, range.max), (1, 18001));
    }
}

#[test]
fn vector_size_method_keeps_only_the_live_initializer() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{closed_world::{Stage, solve}, program_set::ProgramSet, proofs::Making};

    let js = Engine::specialize_module(
        include_str!("../../../quench-bench/primitives/cd/vector_size_method.js"), "size.mjs",
    ).unwrap();
    let lua = compiler::compile_chunk(
        include_bytes!("../../../quench-bench/primitives/cd/vector_size_method.lua"), "size.lua",
    ).unwrap();
    for (program, stage) in [
        (&js, Stage::closed_host(["console".to_owned(), "process".to_owned()])),
        (&lua, Stage::bare_host(&LuaHost::new("size.lua", Vec::new()), "_G")),
    ] {
        let set = ProgramSet::new(vec![program]).unwrap();
        let world = solve(stage, &set, &[0]).unwrap();
        let mut records = 0;
        for id in 0..world.summary_count() as u32 {
            let Some(source) = world.proven(|p| p.source_of(id)) else { continue };
            for (pc, ins) in set.record(source).instructions().enumerate() {
                // The vector starts with storage, first_idx, last_idx. The JS
                // method is static and the Lua redirect is a separate record.
                if ins.op() != Op::MakeObjectLiteral || ins.c() < 3 { continue }
                let Some(Making::Record(site)) = world.proven(|p| p.making_at(id, pc)) else { continue };
                let stores = world.proven(|p| p.literal_stores(id, pc, site)).unwrap();
                assert_eq!(stores.len(), 1);
                assert_eq!(stores[0].1, ins.register_b().offset(2));
                records += 1;
            }
        }
        assert_eq!(records, 1);
    }
}

#[test]
fn vector_size_requires_a_preserved_store() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let input = include_str!("../../../quench-bench/primitives/cd/vector_size.js");
    for (js, forward) in [
        (input.to_owned(), true),
        (format!("console.log = console.log;\n{input}"), false),
        (input.replace("console.log(", "console.log(n); console.log("), false),
        (input.replace("console.log(", "if (n) v.last_idx = 3; console.log("), false),
    ] {
        let program = Engine::specialize_module(&js, "size.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let reused = program.function(0).instructions().zip(&root.before).any(|(ins, row)| {
            ins.field_lookup().is_some()
                && matches!(row.as_ref().and_then(|r| r.effect), Some(Effect::Alias(_)))
        });
        assert_eq!(reused, forward, "{js}");
    }
}

#[test]
fn literal_lookups_follow_the_written_key() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let input = include_str!("../../../quench-bench/primitives/cd/vector_literal.js");
    for (write, constant) in [
        ("v.last_idx = n", true),
        ("const a = v; a.last_idx = n", true),
        ("v.first_idx = n", false),
        ("const a = v; a.first_idx = n", false),
        ("v[process.argv[2]] = n", false),
    ] {
        let js = input.replace("v.last_idx = n", write);
        let program = Engine::specialize_module(&js, "literal.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let folded = root.before.iter().flatten().any(|row| {
            matches!(row.effect, Some(Effect::Constant(v)) if v == quench_runtime::Value::number(1.0))
        });
        assert_eq!(folded, constant, "{write}");
    }
}

#[test]
fn vector_return_across_depths() {
    lookup!("vector_return", 1);
    check_lookup(
        "vector_return_loop",
        include_str!("../../../quench-bench/primitives/cd/vector_return.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_return.lua"),
        include_str!("../../../quench-bench/primitives/cd/vector_return_loop.wat"),
        1,
    );
}

#[test]
fn vector_allocator_across_depths() {
    lookup!("vector_allocator_protected", 1);
    lookup!("vector_allocator", 1);
}

#[test]
fn vector_untouched_across_depths() {
    lookup!("vector_untouched", 1);
    // Distinguish the initializer from the prototype, increment and stored element.
    let js = include_str!("../../../quench-bench/primitives/cd/vector_untouched.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_untouched.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_untouched.wat");
    check_lookup(
        "shifted_first",
        &js.replace("first_idx = 1", "first_idx = -8"),
        &lua.replace("first_idx = 1", "first_idx = -8"),
        &wasm.replace("(i32.store (i32.const 8) (i32.const 1))", "(i32.store (i32.const 8) (i32.const -8))"),
        -8,
    );
}

#[test]
fn private_method_preserves_only_untouched_initial_fields() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_untouched.js");
    let changed = src.replace("first_idx = 1", "first_idx = 6");
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace("v.first_idx", "v.missing"), true);
    check_increment_source(src.replace("this.last_idx = this.last_idx + 1", "this.first_idx = 6"), false);
}

#[test]
fn independent_callee_lookup_preserves_the_indexed_read() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_lookup_index.js");
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[4]"), true);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&format!("console.log = console.log;\n{src}"), false);
}

#[test]
fn independent_callee_lookup_preserves_the_receiver_read() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_lookup.js");
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.clone(), false);
    check_increment_source(format!("console.log = console.log;\n{changed}"), true);
    check_increment_source(changed.replace("console.log(v.last_idx", "v.last_idx = 9; console.log(v.last_idx"), true);
}

#[test]
fn allocation_helper_preserves_only_private_increment() {
    for src in [
        include_str!("../../../quench-bench/primitives/cd/vector_alloc_step.js"),
        include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.js"),
    ] {
        check_private_increment(src);
        let noisy = src.replace("return {n};", "console.log(1); return {n};").replace("last_idx + 1", "last_idx + 5");
        check_increment_source(noisy, true);
    }
}

#[test]
fn indexed_write_requires_the_fresh_returned_child() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.js");
    let read = src.replace("v.last_idx", "v.storage[1]");
    check_push(&read, true);
    check_push(&read.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&read.replace("] = 7", "] = 7; this.storage = allocArray(10);"), false);
    let shared = read.replace("return {n};", "return shared;");
    check_push(&format!("const shared = {{n: 10}};\n{shared}"), false);
}

fn check_private_increment(js: &str) {
    for (prefix, retained) in [
        ("", false),
        ("let alias = v; alias.last_idx = 7;", true),
        ("console.log(v);", true),
    ] {
        let source = js.replace("last_idx + 1", "last_idx + 5").replace("total +=", &format!("{prefix} total +="));
        check_increment_source(source, retained);
    }
}

fn check_increment_source(source: String, retained: bool) {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let program = Engine::specialize_module(&source, "increment.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let bodies = solve_js(&set);
    let entry = bodies[0].as_ref().unwrap();
    let effects = || entry.before.iter().flatten().filter_map(|r| r.effect);
    assert_eq!(effects().any(|e| matches!(e, Effect::Direct(_))), retained, "{source}");
    let reads_six = program.function(0).instructions().zip(&entry.before).any(|(ins, row)| {
        ins.op() == quench_runtime::bytecode::Op::GetField
            && matches!(row.as_ref().and_then(|r| r.effect), Some(Effect::Constant(n)) if n.as_int() == Some(6))
    });
    assert_eq!(reads_six, !retained, "{source}");
}

#[test]
fn indexed_write_across_depths() {
    let fixtures = [
        ("vector_index", include_str!("../../../quench-bench/primitives/cd/vector_index.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_index.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_index.wat")),
        ("vector_slot", include_str!("../../../quench-bench/primitives/cd/vector_slot.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_slot.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_slot.wat")),
        ("vector_key", include_str!("../../../quench-bench/primitives/cd/vector_key.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_key.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_key.wat")),
        ("vector_stored", include_str!("../../../quench-bench/primitives/cd/vector_stored.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_stored.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_stored.wat")),
        ("vector_child_write", include_str!("../../../quench-bench/primitives/cd/vector_child_write.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_write.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_write.wat")),
    ];
    let cases = [("", 0, 0), ("'run'", 18000, 126000), ("'run','alt'", 9, 63)];
    across_depths(|cap| for (name, js, lua, wasm) in fixtures {
        check_reduction(cap, name, js, lua, wasm, &cases);
        let vary = |s: &str| s.replace("storage[1]", "storage[4]").replace("] = 7", "] = 21").replace("push(7)", "push(21)")
            .replace("last_idx: 1", "last_idx: 4").replace("last_idx = 1", "last_idx = 4");
        let changed = if matches!(name, "vector_key" | "vector_stored" | "vector_child_write") {
            wasm.replace("(i32.const 12) (i32.const 1)", "(i32.const 12) (i32.const 4)")
                .replace("(i32.load (local.get $v)) (i32.const 4)", "(i32.load (local.get $v)) (i32.const 16)")
        } else {
            wasm.replace("(i32.const 4)", "(i32.const 16)")
        }.replace("(i32.const 7)", "(i32.const 21)");
        check_reduction(cap, "rekey", &vary(js), &vary(lua), &changed, &[("'run','alt'", 9, 189)]);
    });
}

#[test]
fn indexed_write_then_increment_across_depths() {
    let fixtures = [
        ("vector_advance", include_str!("../../../quench-bench/primitives/cd/vector_advance.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_advance.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_advance.wat")),
        ("vector_push", include_str!("../../../quench-bench/primitives/cd/vector_push.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_push.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_push.wat")),
        ("vector_payload", include_str!("../../../quench-bench/primitives/cd/vector_payload.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_payload.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_payload.wat")),
        ("vector_guard", include_str!("../../../quench-bench/primitives/cd/vector_guard.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_guard.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_guard.wat")),
        ("vector_bound", include_str!("../../../quench-bench/primitives/cd/vector_bound.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_bound.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_bound.wat")),
        ("vector_child_dead_loop", include_str!("../../../quench-bench/primitives/cd/vector_child_dead_loop.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_dead_loop.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_dead_loop.wat")),
        ("vector_child_add", include_str!("../../../quench-bench/primitives/cd/vector_child_add.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_add.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_add.wat")),
        ("vector_child_chain", include_str!("../../../quench-bench/primitives/cd/vector_child_chain.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_chain.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_chain.wat")),
        ("vector_child_call", include_str!("../../../quench-bench/primitives/cd/vector_child_call.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_call.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_call.wat")),
        ("vector_child_skip", include_str!("../../../quench-bench/primitives/cd/vector_child_skip.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_skip.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_skip.wat")),
        ("vector_child_advance", include_str!("../../../quench-bench/primitives/cd/vector_child_advance.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_advance.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_child_advance.wat")),
        ("vector_guards", include_str!("../../../quench-bench/primitives/cd/vector_guards.js"),
            include_str!("../../../quench-bench/primitives/cd/vector_guards.lua"),
            include_str!("../../../quench-bench/primitives/cd/vector_guards.wat")),
    ];
    let cases = [("", 0, 0), ("'run'", 18000, 162000), ("'run','alt'", 9, 81)];
    across_depths(|cap| for (name, js, lua, wasm) in fixtures {
        check_reduction(cap, name, js, lua, wasm, &cases);
        let vary = |s: &str| s.replace("storage[1]", "storage[4]").replace("] = 7", "] = 21")
            .replace("return 7", "return 21").replace("return 5", "return 19")
            .replace("push(7)", "push(21)").replace("last_idx: 1", "last_idx: 4").replace("last_idx = 1", "last_idx = 4");
        let changed = wasm.replace("(i32.const 12) (i32.const 1)", "(i32.const 12) (i32.const 4)")
            .replace("(i32.load (local.get $v)) (i32.const 4)", "(i32.load (local.get $v)) (i32.const 16)")
            .replace("(i32.const 7)", "(i32.const 21)")
            .replace("(func $base (result i32) (i32.const 5))", "(func $base (result i32) (i32.const 19))");
        check_reduction(cap, "rekey_advance", &vary(js), &vary(lua), &changed, &[("'run','alt'", 9, 234)]);
    });
}

#[test]
fn indexed_store_requires_same_key_and_private_lifetime() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_index.js");
    let direct = [
        ("storage[1]", "storage[4]", true),
        ("storage[1] =", "storage[2] =", false),
        ("total +=", "let a = storage; a[1] = 9; total +=", false),
        ("total +=", "console.log(storage); total +=", false),
        ("const n =", "Object.defineProperty(Object.prototype,'1',{set(x){console.log(x)}}); const n =", false),
    ];
    let slot = include_str!("../../../quench-bench/primitives/cd/vector_slot.js");
    let nested = [
        ("storage[1]", "storage[4]", true),
        ("storage[1] =", "storage[2] =", false),
        ("total +=", "let a = v.storage; a[1] = 9; total +=", false),
        ("total +=", "v.storage = {n:9}; total +=", false),
        ("total += v.storage[1];", "total += v.storage[1]; console.log(v.storage);", false),
    ];
    for (input, cases) in [(js, direct), (slot, nested)] {
        for (from, to, folded) in cases {
            check_index(&input.replace(from, to), folded);
        }
    }
    check_index(&slot.replace("v.storage[1] = 7;", "if (i === 2) v.storage[1] = 7;"), false);
}

#[test]
fn sibling_index_requires_a_stable_key_and_receiver() {
    let key = include_str!("../../../quench-bench/primitives/cd/vector_key.js");
    check_index(key, true);
    check_index(&key.replace("last_idx: 1", "last_idx: 4"), true);
    check_index(&key.replace("total +=", "v.last_idx = 2; total +="), false);
    check_index(&key.replace("total +=", "v.storage = {n: 9}; total +="), false);
    check_index(&key.replace("total +=", "let a = v.storage; a[1] = 9; total +="), false);
}

#[test]
fn indexed_write_survives_only_an_independent_update() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_advance.js");
    check_index(src, true);
    check_index(&src.replace("storage[1]", "storage[v.last_idx]"), false);
    check_index(&src.replace("storage[1]", "storage[2]"), false);
    check_index(&src.replace("total +=", "v.storage = {n: 9}; total +="), false);
    check_index(&src.replace("total +=", "console.log(v); total +="), false);
}

#[test]
fn method_updates_require_owned_storage_and_a_single_consumer() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_push.js");
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[2]"), false);
    check_push(&src.replace("v.push();", "v.push(); v.push();"), false);
    check_push(&src.replace("total +=", "console.log(v.storage); total +="), false);
    check_push(&src.replace("this.storage[this.last_idx]", "console.log(1); this.storage[this.last_idx]"), false);
    let shared = src.replace("function Vector()", "const shared = {n:10}; function Vector()");
    check_push(&shared.replace("this.storage = {n: size}", "this.storage = shared"), false);
    check_push(&shared.replace("this.first_idx = 1;", "this.storage = shared; this.first_idx = 1;"), false);
    let payload = include_str!("../../../quench-bench/primitives/cd/vector_payload.js");
    check_push(payload, true);
    check_push(&payload.replace("function(x)", "function(unused, x)").replace("push(7)", "push(11, 7)"), true);
    check_push(&payload.replace("v.push(7);", "v.push(i);"), false);
    let stored = include_str!("../../../quench-bench/primitives/cd/vector_stored.js");
    check_push(stored, true);
    check_push(&stored.replace("storage[1]", "storage[2]"), false);
    check_push(&stored.replace("v.storage[1]", "v.storage[1]; console.log(v.last_idx)"), false);
    let guarded = include_str!("../../../quench-bench/primitives/cd/vector_guard.js");
    check_push(guarded, true);
    check_push(&guarded.replace("this.storage == null", "this.storage != null"), false);
    check_push(&guarded.replace("this.storage[", "console.log(1); this.storage["), false);
    let bounded = include_str!("../../../quench-bench/primitives/cd/vector_bound.js");
    check_push(bounded, true);
    check_push(&bounded.replace("size = 10", "size = 1"), true);
    check_push(&bounded.replace("size = 10", "size = 0"), false);
    check_push(&bounded.replace("storage.n", "storage.absent"), false);
}

#[test]
fn guarded_method_reads_require_a_silent_path() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_guards.js");
    let bound = "if (this.last_idx > this.storage.n) return;";
    check_push(src, true);
    check_push(&src.replace(bound, &format!("{bound} {bound}")), true);
    check_push(&src.replace("size = 10", "size = 0"), false);
    check_push(&src.replace(bound, &format!("console.log(1); {bound}")), false);
}

#[test]
fn assigned_element_requires_the_same_private_child_and_key() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_write.js");
    let write = "this.storage[1] = 7";
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[4]"), true);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&src.replace(write, &format!("console.log(1); {write}")), false);
    check_push(&src.replace(write, &format!("{write}; this.storage = {{n: 10}}")), false);
    check_push(&src.replace("v.init();", "v.init(); v.storage[1] = 9;"), false);
    let shared = src.replace("{n: 10}", "shared");
    check_push(&format!("const shared = {{n: 10}};\n{shared}"), false);
}

fn check_push(source: &str, folded: bool) {
    use quench_runtime::staged::abstract_frame::Effect;
    let rows = checked_index_rows(source, folded);
    assert_eq!(rows.iter().any(|(_, e)| matches!(e, Effect::Direct(_))), !folded, "{source}");
}

fn check_index(source: &str, folded: bool) {
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::abstract_frame::Effect;
    let rows = checked_index_rows(source, folded);
    assert_eq!(rows.iter().any(|e| matches!(e, (Op::SetIndex, Effect::Virtual))), folded, "{source}");
}

fn checked_index_rows(source: &str, folded: bool) -> Vec<(quench_runtime::bytecode::Op, quench_runtime::staged::abstract_frame::Effect)> {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let program = Engine::specialize_module(source, "index.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let bodies = solve_js(&set);
    let root = bodies[0].as_ref().unwrap();
    let rows: Vec<_> = program.function(0).instructions().zip(&root.before)
        .filter_map(|(i, row)| Some((i.op(), row.as_ref()?.effect?))).collect();
    use quench_runtime::bytecode::Op;
    assert_eq!(rows.iter().any(|e| matches!(e, (Op::GetIndex, Effect::Constant(n)) if n.as_int() == Some(7))), folded, "{source}");
    rows
}

#[test]
fn canonical_additive_proof_requires_a_fitting_result() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    use quench_runtime::bytecode::Op;
    let js = include_str!("../../../quench-bench/primitives/cd/vector_index.js");
    for (first, op, expected) in [
        (7, "+ 2", Some(9)),
        (7, "- 9", Some(-2)),
        (i32::MAX, "+ 1", None),
        (i32::MIN, "- 1", None),
        (0, "* -1", None),
    ] {
        let source = js.replace("] = 7", &format!("] = {first}"))
            .replace("+= storage[1];", &format!("+= storage[1] {op};"));
        let program = Engine::specialize_module(&source, "bounds.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let bodies = solve_js(&set);
        let root = bodies[0].as_ref().unwrap();
        let (_, row) = program.function(0).instructions().zip(&root.before)
            .find(|(i, _)| i.op() == Op::Binary).unwrap();
        let result = match row.as_ref().unwrap().effect {
            Some(Effect::Constant(value)) => Some(value.as_int().unwrap()),
            None => None,
            _ => panic!("unexpected arithmetic effect for {first} {op}"),
        };
        assert_eq!(result, expected, "{first} {op}");
    }
}

#[test]
fn signed_join_preserves_the_range_for_word_consumers() {
    use quench_runtime::staged::{abstract_frame::Slot, abstract_stage::{Abstract, AbstractValue, int_range}};
    use quench_runtime::typed_ir::{IntRange, Type};
    let immediate = |n: i32| Slot {
        value: AbstractValue::constant(u64::from(n as u32)),
        ty: Type::int(IntRange::singleton(i64::from(n))),
    };
    let mut stage = Abstract::default();
    let (low, high) = (immediate(-3), immediate(17));
    for (a, b) in [(low, high), (high, low)] {
        let joined = a.join(&mut stage, b);
        let expected = IntRange { min: -3, max: 17 };
        assert_eq!(joined.ty.int_range(), Some(expected));
        assert_eq!(int_range(joined.value), expected);
        assert_eq!(joined.join(&mut stage, a), joined);
    }
}

#[test]
fn assigned_element_composes_with_receiver_increment() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_advance.js");
    let pair = "(v.last_idx + v.storage[1])";
    check_push(src, true);
    check_push(&src.replace(pair, "v.storage[1]"), true);
    check_private_increment(&src.replace(pair, "v.last_idx"));
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&src.replace("] = 7", "] = 7; this.storage = {n: 10}"), false);
}

#[test]
fn forward_jump_preserves_only_the_selected_arm() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_skip.js");
    let skipped = include_str!("../../../quench-bench/primitives/cd/vector_child_dead_loop.js");
    check_push(skipped, true);
    check_push(&skipped.replace("while (j < 1) j = j + 1;",
        "while (j < 1) { while (j < 1) j = j + 1; }"), true);
    check_push(&skipped.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(src, true);
    check_push(&src.replace("else return;", "else { console.log(1); return; }"), true);
    check_push(&src.replace("this.storage = {n: 10};", "{ console.log(1); this.storage = {n: 10}; }"), false);
    check_push(&src.replace("this.last_idx = this.last_idx + 1;",
        "while (this.last_idx < 3) this.last_idx = this.last_idx + 1;"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn scalar_helper_requires_a_silent_body() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_call.js");
    check_push(src, true);
    check_push(&src.replace("return 7", "console.log(1); return 7"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn scalar_calls_compose_only_through_proven_targets() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_chain.js");
    check_push(src, true);
    check_push(&src.replace("return base()", "const x = base(); return x"), true);
    check_push(&src.replace("return base()", "const x = base(); return base()"), true);
    check_push(&src.replace("return 7", "return base()"), false);
    let nested = src.replace("return 7", "return inner()");
    check_push(&format!("function inner() {{return 7;}}\n{nested}"), true);
    check_push(&src.replace("return 7", "console.log(1); return 7"), false);
    check_push(&src.replace("return base()", "console.log(1); return base()"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn folded_arithmetic_keeps_the_producer_proof() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_add.js");
    check_push(src, true);
    check_push(&src.replace("return 5", "return 9").replace("base() + 2", "base() - 2"), true);
    check_push(&src.replace("return 5", "console.log(1); return 5"), false);
    check_push(&src.replace("return base()", "console.log(1); return base()"), false);
    check_push(&src.replace("return 5", "return {valueOf() { console.log(1); return 5; }}"), false);
    check_push(&src.replace("base() + 2", "base() + base() - 3"), true);
    check_push(&src.replace("return 5", "return 2147483647"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}
/// The lookup has no normal result while pending. Only the fallback can
/// be created after the catch. The private receiver can then fold away.
#[test]
fn cd_keeps_only_referenced_call_versions() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };
    let source = include_bytes!("../../../quench-bench/lua/awfy/cd.lua");
    let program = compiler::compile_chunk(source, "cd.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let mut stage = Abstract::bare_host(&LuaHost::new("cd.lua", Vec::new()), "_G");
    let entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));

    // Dynamic calls can select any lexical function. A version, including
    // a cycle of mutually recursive versions, needs a path from one.
    let lexical = program.function_count();
    let mut seen = vec![false; solved.len()];
    let mut work: Vec<_> = (0..lexical).filter(|&i| solved[i].is_some()).collect();
    while let Some(id) = work.pop() {
        if std::mem::replace(&mut seen[id], true) {
            continue;
        }
        let body = solved[id].as_ref().expect("missing direct target");
        for row in body.before.iter().flatten() {
            if let Some(Effect::Direct(target) | Effect::Super(target)) = row.effect {
                work.push(target as usize);
            }
        }
    }
    assert!(seen[lexical..].contains(&true));
    for (id, body) in solved.iter().enumerate().skip(lexical) {
        assert_eq!(seen[id], body.is_some(), "version {id}");
    }
}

#[test]
fn protected_allocator_only_keeps_executable_creations() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };
    let protected = include_str!("../../../quench-bench/primitives/cd/vector_allocator_protected.lua");
    let program = compiler::compile_chunk(protected.as_bytes(), "allocator.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let mut stage = Abstract::bare_host(&LuaHost::new("allocator.lua", Vec::new()), "_G");
    let root = program.function(0);
    let entry = AbstractFrame::new(usize::from(root.registers), Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
    let body = solved[0].as_ref().unwrap();
    let mut creations = root.instructions().enumerate()
        .filter(|(_, ins)| ins.op() == quench_runtime::bytecode::Op::MakeClosure)
        .skip(1).take(2);
    for live in [false, true] {
        let (pc, ins) = creations.next().unwrap();
        assert_eq!(body.before[pc].is_some(), live, "creation at {pc}");
        if !live {
            assert!(!solved.iter().flatten().any(|b| b.source == ins.imm()), "unmade allocator at {pc}");
        }
    }
    use quench_runtime::staged::abstract_frame::Effect;
    assert!(root.instructions().zip(&body.before).any(|(ins, row)| {
        ins.op() == quench_runtime::bytecode::Op::GetField
            && matches!(row.as_ref().and_then(|r| r.effect), Some(Effect::Constant(n)) if n.as_int() == Some(1))
    }));
}

#[test]
fn protected_status_preserves_effects_before_throw_and_in_catch() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let source = include_str!("../../../quench-bench/primitives/cd/vector_allocator_protected.js");
    for (input, fold) in [
        (source.to_owned(), true),
        (source.replace("throw 'missing'", "console.log('attempt'); throw 'missing'"), false),
        (source.replace("return false", "console.log('caught'); return false"), false),
    ] {
        let program = Engine::specialize_module(&input, "protected.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let folded = root.before.iter().flatten().any(|row| {
            matches!(row.effect, Some(Effect::Constant(value)) if value == quench_runtime::Value::FALSE)
        });
        assert_eq!(folded, fold, "{input}");
    }
}

#[test]
fn vector_first_write_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_first_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_first_write.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_first_write.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 7), ("'run','alt'", 9, 7)];
    across_depths(|cap| {
        check_reduction(cap, "vector_first_write", js, lua, wasm, &cases);
        // A second zero-trip invocation sees the previous write on a live instance.
        check_wasm(cap, wasm, "reduce", &[([0], 0), ([9], 7), ([0], 7)]);
    });
}

#[test]
fn first_write_requires_a_visit_and_the_initial_key() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };
    let js = include_str!("../../../quench-bench/primitives/cd/vector_first_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_first_write.lua");
    for (from, to, expected) in [
        ("] = 7", "] = 13", Some(13)),
        ("n > 0", "n >= 0", None),
        ("storage[1]", "storage[2]", None),
        ("i = 1", "i = 12", None),
    ] {
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js.replace(from, to), "first.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.replace(from, to).as_bytes(), "first.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("first.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let read = program.function(0).instructions().enumerate()
                .filter(|(_, op)| op.op() == Op::GetIndex).last().unwrap().0;
            let effect = solved[0].as_ref().unwrap().before[read].as_ref().and_then(|r| r.effect);
            let value = match effect { Some(Effect::Constant(x)) => x.as_int(), _ => None };
            assert_eq!(value, expected, "{to} {effect:?}");
        }
    }
}

#[test]
fn vector_bound_write_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 7), ("'run','alt'", 9, 7)];
    across_depths(|cap| {
        check_reduction(cap, "vector_bound_write", js, lua, wasm, &cases);
        // A zero bound reads the untouched byte even on a reused instance.
        check_wasm(cap, wasm, "reduce", &[([0], 0), ([9], 7), ([0], 0)]);
    });
}

#[test]
fn bound_write_projection_requires_matching_key_bound_and_visit() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };
    let js = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_bound_write.lua");
    for (from, to, expected) in [
        ("] = 7", "] = 13", Some(13)),
        ("n > 0", "n >= 0", None),
        ("storage[n]", "storage[2]", None),
        ("last_idx + 1", "last_idx + 2", None),
        ("i = 1", "i = 2", None),
        ("last_idx = 1", "last_idx = 2", None),
        ("storage[n]", "storage[n + 1]", None),
    ] {
        for is_js in [true, false] {
            let source = if is_js { js } else { lua };
            let changed = if is_js && from == "last_idx = 1" {
                source.replace("last_idx: 1", "last_idx: 2")
            } else {
                source.replace(from, to)
            };
            assert_ne!(source, changed, "{from}");
            let source = changed;
            let (program, mut stage) = if is_js {
                let mut stage = Abstract::default();
                stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
                (Engine::specialize_module(&source, "bound.mjs").unwrap(), stage)
            } else {
                let host = LuaHost::new("bound.lua", Vec::new());
                (compiler::compile_chunk(source.as_bytes(), "bound.lua").unwrap(), Abstract::bare_host(&host, "_G"))
            };
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let read = program.function(0).instructions().enumerate()
                .filter(|(_, op)| op.op() == Op::GetIndex).last().unwrap().0;
            let effect = solved[0].as_ref().unwrap().before[read].as_ref().and_then(|r| r.effect);
            let value = match effect { Some(Effect::Constant(x)) => x.as_int(), _ => None };
            assert_eq!(value, expected, "{to} {effect:?}");
        }
    }
}

#[test]
fn vector_key_write_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_key_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_key_write.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_key_write.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| {
        check_reduction(cap, "vector_key_write", js, lua, wasm, &cases);
        check_wasm(cap, wasm, "reduce", &[([255], 255), ([256], 0), ([257], 1), ([0], 0)]);
    });
}

fn check_index_forwarding(js: &str, lua: &str, mutations: &[(&str, &str, bool)]) {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };
    for &(from, to, forwarded) in mutations {
        let mutate = |source: &str, from: &str, to: &str| {
            let changed = source.replace(from, to);
            if from != to { assert_ne!(source, changed, "mutation {from} -> {to}"); }
            changed
        };
        let lua_field = |text: &str| text.replace("this", "self").replace("last_idx: ", "last_idx = ").replace("n: ", "n = ").replace("storage: ", "storage = ");
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        let lua = mutate(lua, &lua_field(from), &lua_field(to));
        for (program, mut stage) in [
            (Engine::specialize_module(&mutate(js, from, to), "key.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.as_bytes(), "key.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("key.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let (pc, read) = program.function(0).instructions().enumerate()
                .filter(|(_, op)| op.op() == Op::GetIndex).last().unwrap();
            let effect = solved[0].as_ref().unwrap().before[pc].as_ref().and_then(|r| r.effect);
            assert_eq!(matches!(effect, Some(Effect::Alias(src)) if Some(src) == read.operand_c().register_index()),
                forwarded, "{to} {effect:?}");
        }
    }
}

#[test]
fn indexed_value_requires_the_same_own_key() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_key_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_key_write.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("last_idx + 1", "last_idx + 2", false),
        ("n > 0", "n >= 0", false),
        ("] = this.last_idx", "] = this.first_idx", false),
    ]);
}

#[test]
fn vector_argument_write_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_argument_write", js, lua, wasm, &cases));
}

#[test]
fn argument_write_projection_requires_exact_counter_and_seed() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_argument_write.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("advance(i)", "advance(n)", false),
        ("advance(i)", "advance(i+1)", false),
        ("i = 1", "i = 2", false),
        ("last_idx: 1", "last_idx: 2", false),
    ]);
}

#[test]
fn vector_capacity_write_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_capacity_write", js, lua, wasm, &cases));
}

#[test]
fn capacity_write_projection_requires_capacity_and_exact_counter() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_capacity_write.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("elem > 18000", "elem > 17999", false),
        ("elem > 18000", "elem >= 18000", false),
        ("advance(i)", "advance(n)", false),
    ]);
}

#[test]
fn vector_index_guard_projection_requires_receiver_ceiling_and_exact_counter() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("this.last_idx > 18000", "this.last_idx > 17999", false),
        ("this.last_idx > 18000", "this.last_idx >= 18000", false),
        ("last_idx + 1", "last_idx + 2", false),
        ("this.last_idx > 18000", "this.first_idx > 0", false),
        ("advance(i)", "advance(n)", false),
    ]);
}

#[test]
fn vector_index_guard_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_index_guard.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_index_guard", js, lua, wasm, &cases));
}

#[test]
fn vector_nested_guard_projection_requires_nested_capacity_and_exact_counter() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("n: 18000", "n: 17999", false),
        ("n: 18000", "n: 18001", true),
        ("advance(i)", "advance(n)", false),
        ("this.last_idx > this.storage.n", "this.last_idx >= this.storage.n", false),
        ("last_idx + 1", "last_idx + 2", false),
        ("this.last_idx > this.storage.n", "this.first_idx > 0", false),
    ]);
}

#[test]
fn vector_nested_guard_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_nested_guard.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_nested_guard", js, lua, wasm, &cases));
}

#[test]
fn vector_dual_guard_projection_requires_capacity_and_exact_counter() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("n: 18000", "n: 17999", false),
        ("advance(i)", "advance(n)", false),
        ("last_idx + 1", "last_idx + 2", false),
    ]);
    let repeat = |source: &str, guard: &str| source.replace(guard, &format!("{guard}\n    {guard}"));
    check_index_forwarding(
        &repeat(js, "if (this.storage == null) return;"),
        &repeat(lua, "if self.storage == nil then return end"),
        &[("storage[n]", "storage[n]", true)],
    );
}

#[test]
fn vector_dual_guard_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_dual_guard.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_dual_guard", js, lua, wasm, &cases));
}

#[test]
fn vector_cold_alloc_projection_requires_capacity_and_exact_counter() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.lua");
    check_index_forwarding(js, lua, &[
        ("storage[n]", "storage[n]", true),
        ("storage[n]", "storage[1]", true),
        ("storage: {n: 18000}", "storage: {n: 17999}", false),
        ("this.storage = {n: 18000}", "this.storage = {n: 7}", true),
        ("advance(i)", "advance(n)", false),
        ("last_idx + 1", "last_idx + 2", false),
    ]);
}

#[test]
fn vector_cold_alloc_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_cold_alloc.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 80), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_cold_alloc", js, lua, wasm, &cases));
}

#[test]
fn vector_loop_alloc_across_depths() {
    let js = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.lua");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.wat");
    let cases = [("", 0, 0), ("'run'", 18000, 7), ("'run','alt'", 9, 7)];
    across_depths(|cap| check_reduction(cap, "vector_loop_alloc", js, lua, wasm, &cases));
}

#[test]
fn vector_loop_alloc_requires_observable_guarded_initialization() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.js");
    for (from, to, folded) in [
        ("== null", "=== null", true),
        ("if (this.storage", "console.log(1); if (this.storage", false),
        ("console.log(0)", "console.log(v.storage)", false),
        ("v.advance(i);", "v.storage = {n: 7};", false),
        ("v.advance(i);", "v.advance(i); v.storage.n = 9;", false),
        ("if (this.storage == null)", "if (this.storage)", false),
    ] {
        let source = js.replace(from, to);
        assert_ne!(source, js);
        let program = Engine::specialize_module(&source, "loop_alloc.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let retired = root.before.iter().flatten().any(|row|
            matches!(row.effect, Some(Effect::Constant(n)) if n.as_int() == Some(7)));
        assert_eq!(retired, folded, "{source}");
    }
}

#[test]
fn vector_first_alloc_across_depths() {
    lookup!("vector_first_alloc", 10);
}

#[test]
fn vector_first_alloc_requires_private_own_data_and_quiet_factory() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_first_alloc.js");
    for (from, to, folded) in [
        ("== null", "=== null", true),
        ("storage: null", "storage: undefined", true),
        ("storage: null", "storage: {n: 7}", false),
        ("return {", "console.log(1); return {", false),
        ("v.advance(1);", "v.advance(1); v.storage.n = 7;", false),
        ("v.advance(1);", "v.advance(1); console.log(v.storage);", false),
        ("advance: vectorAdvance", "get advance() { console.log(1); return vectorAdvance; }", false),
    ] {
        let source = js.replace(from, to);
        assert_ne!(source, js);
        let program = Engine::specialize_module(&source, "first.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let retired = root.before.iter().flatten().any(|row|
            matches!(row.effect, Some(Effect::Constant(n)) if n.as_int() == Some(10)));
        assert_eq!(retired, folded, "{source}");
    }
}

#[test]
fn vector_repeat_alloc_across_depths() {
    lookup!("vector_repeat_alloc", 10);
    // Change the live child between visits. Reallocating would reset it to 10.
    let js = include_str!("../../../quench-bench/primitives/cd/vector_repeat_alloc.js")
        .replacen("v.advance(1);", "v.advance(1); v.storage.n = 7;", 1);
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_repeat_alloc.lua")
        .replacen("v:advance(1)", "v:advance(1) v.storage.n = 7", 1);
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_repeat_alloc.wat")
        .replacen("(call $initialize (local.get $v))",
            "(call $initialize (local.get $v)) (i32.store (i32.load (local.get $v)) (i32.const 7))", 1);
    check_lookup("preserved_child", &js, &lua, &wasm, 7);
}

#[test]
fn vector_repeat_alloc_requires_a_stable_guard_and_binding() {
    use quench_runtime::staged::{abstract_frame::Effect, program_set::ProgramSet};
    let js = include_str!("../../../quench-bench/primitives/cd/vector_repeat_alloc.js");
    for (from, to, folded) in [
        ("== null", "=== null", true),
        ("v.advance(1);", "v.advance(1); v.advance(1);", true),
        ("v.advance(1);", "v.advance(1); v.storage.n = 7;", false),
        ("v.advance(1);", "v.advance(1); console.log(1);", false),
        ("if (this.storage", "console.log(1); if (this.storage", false),
        ("storage: null", "storage: {n: 7}", false),
        ("== null", "!= null", false),
        ("== null", "=== undefined", false),
        ("this.storage = {n:", "this.other = {n:", false),
    ] {
        let source = js.replace(from, to);
        assert_ne!(source, js);
        let program = Engine::specialize_module(&source, "repeat.mjs").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let solved = solve_js(&set);
        let root = solved[0].as_ref().unwrap();
        let projected = root.before.iter().flatten().any(|row|
            matches!(row.effect, Some(Effect::Constant(n)) if n.as_int() == Some(10)));
        assert_eq!(projected, folded, "{source}");
    }
}

#[test]
fn vector_size_limit_across_depths() {
    check_first_index!("vector_size_limit", 0, 9);
    let js = include_str!("../../../quench-bench/primitives/cd/vector_size_limit.js").replace("n: 18000", "n: 9");
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_size_limit.lua").replace("n=18000", "n=9");
    let wasm = include_str!("../../../quench-bench/primitives/cd/vector_size_limit.wat").replace("18000", "9");
    let cases = [("", 0, 0), ("'run'", 18000, 9), ("'run','alt'", 9, 9)];
    across_depths(|cap| check_reduction(cap, "vector_size_limit_small", &js, &lua, &wasm, &cases));
}

#[test]
fn growth_guard_requires_the_original_capacity() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_limit_guard.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_limit_guard.lua");
    // The mutated guards take opposite paths at n=3 and n=5. A write
    // through an alias can precede the definition of both operands.
    for (pre, post, folded) in [
        ("", "", true),
        ("a.n=4;", "", false),
        ("let alias=a; alias.n=4;", "", false),
        ("", "v.storage={n:4};", false),
        ("", "v.last=4;", false),
    ] {
        let js = js.replace("const v", &format!("{pre} const v"))
            .replace("if (v.last", &format!("{post} if (v.last"));
        let lua = lua.replace("local v", &format!("{} local v", pre.replace("let ", "local ")))
            .replace("if v.last", &format!("{} if v.last", post.replace("n:", "n=")));
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js, "guard.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.as_bytes(), "guard.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("guard.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let pc = program.function(0).instructions().enumerate()
                .skip_while(|(_, ins)| ins.op() != Op::SetIndex)
                .find(|(_, ins)| ins.op() == Op::JumpBinaryFalse).unwrap().0;
            let effect = solved[0].as_ref().unwrap().before[pc].as_ref().unwrap().effect;
            let branch = match effect { Some(Effect::Branch(taken)) => Some(taken), _ => None };
            assert_eq!(branch, folded.then_some(false), "{pre} {post}");
        }
    }
}

#[test]
fn copy_factory_preserves_argument_identity_and_observers() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet, Arguments, Invocation,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_factory.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_factory.lua");
    for (init, selected) in [
        ("return {n=n}", Some(1)),
        ("n=17; return {n=n}", None),
        ("print(n); return {n=n}", None),
        ("local t={}; t.n=n; return t", Some(1)),
        ("local t={}; t.n=other; return t", Some(0)),
        ("local t={}; t.m=n; return t", None),
        ("local t={}; t.n=n; t.n=other; return t", None),
        ("local t={}; t.n=n; print(n); return t", None),
    ] {
        let change = |text: &str| text.replace("alloc(n)", "alloc(other,n)")
            .replace("alloc(2 *", "alloc(19,2 *");
        let lua = change(lua).replace("return {n=n}", init);
        let js_init = init.replace("print", "console.log").replace("local ", "let ").replace("{n=n}", "{n:n}");
        let js = change(js).replace("return {n:n}", &js_init);
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js, "factory.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.as_bytes(), "factory.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("factory.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let (pc, ins) = program.function(0).instructions().enumerate()
                .find(|(_, ins)| ins.op() == Op::Call).unwrap();
            let call = Invocation::of(ins, set.context(0)).unwrap();
            let Arguments::Window { first, .. } = call.arguments else { panic!("expected direct call") };
            let effect = solved[0].as_ref().unwrap().before[pc].as_ref().unwrap().effect;
            let alias = match effect { Some(Effect::Alias(reg)) => Some(reg), _ => None };
            assert_eq!(alias, selected.map(|index| first.offset(index)), "{init} {effect:?}");
        }
    }
}

#[test]
fn counted_window_liveness_distinguishes_preparation_from_step() {
    use quench_runtime::bytecode::{LoopWindow, Op};
    use quench_runtime::compile::liveness::{register_in, transfer};

    let lua = include_bytes!("../../../quench-bench/primitives/cd/copy_factory.lua");
    let program = quench_lua::compiler::compile_chunk(lua, "factory.lua").unwrap();
    let mut phases = [0, 0];
    for ins in program.function(0).instructions() {
        let (base, step) = match ins.op() {
            Op::CountedLoopPrep => (ins.register_a(), false),
            Op::CountedLoopStep => (ins.register_b(), true),
            _ => continue,
        };
        phases[usize::from(step)] += 1;
        let window = LoopWindow::new(base).unwrap();
        let (reads, _) = transfer(ins, &program, &program.field_sites, &program.superinstructions);
        for input in [window.counter(), window.limit(), window.step()] {
            assert!(register_in(reads, input.index()));
        }
        for state in [window.remaining(), window.mode()] {
            assert_eq!(register_in(reads, state.index()), step);
        }
    }
    assert_eq!(phases, [2, 2]);
}

#[test]
fn copy_retirement_waits_for_the_final_indexed_reader() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_factory_index.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_factory_index.lua");
    // The first three indices exist on both paths. A fourth may be
    // absent, and a separate source reader still needs the original fill.
    for (key, extra, covered) in [
        ("n", "", true), ("n", "a[n-1]", true),
        ("1", "", true), ("3", "a[n-1]", true), ("4", "", false),
    ] {
        let observe = |text: &str, print: &str| {
            let text = text.replace("v.storage[n]", &format!("v.storage[{key}]"));
            if extra.is_empty() { text } else { format!("{text}\n{print}({extra});") }
        };
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&observe(js, "console.log"), "copy.mjs").unwrap(), stage),
            (compiler::compile_chunk(observe(lua, "print").as_bytes(), "copy.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("copy.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let body = solved[0].as_ref().unwrap();
            let mut stores = program.function(0).instructions().enumerate()
                .filter(|(_, ins)| ins.op() == Op::SetIndex)
                .map(|(pc, _)| body.before[pc].as_ref().unwrap().effect);
            let fill = stores.next().unwrap();
            // The replacement can still need its write even when the
            // original buffer is already independent of that read.
            if covered {
                assert_eq!(matches!(fill, Some(Effect::Virtual)), extra.is_empty(), "{key} {extra} {fill:?}");
            } else {
                let pc = program.function(0).instructions().enumerate()
                    .filter(|(_, ins)| ins.op() == Op::GetIndex).last().unwrap().0;
                assert!(matches!(body.before[pc].as_ref().unwrap().effect, Some(Effect::Element { .. })));
            }
            assert_eq!(matches!(stores.next(), Some(Some(Effect::Virtual))), covered, "{key} {extra}");
        }
    }
}

#[test]
fn indexed_writes_around_publication_require_an_unobserved_element() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_factory_write.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_factory_write.lua");
    for (before, after, outside, observe, retired) in [
        ("b[1]=17;", "", "", "v.storage.n", true),
        ("b[1]=17; b[2]=23;", "", "", "v.storage.n", true),
        ("b[n]=17;", "", "", "v.storage.n", true),
        ("b[n+1]=17;", "", "", "v.storage.n", true),
        ("b[n+1]=17;", "", "", "v.storage[n+1]", false),
        ("b[1]=17;", "", "", "v.storage[1]", false),
        ("b[n]=17;", "", "", "v.storage[n]", false),
        ("", "v.storage[n+1]=17;", "", "v.storage.n", true),
        ("", "v.storage[n+1]=17;", "", "v.storage[n+1]", false),
        ("", "v.storage[n+1]=17;", "", "v.storage[1]", false),
        ("", "", "v.storage[n+1]=17;", "v.storage.n", true),
        ("", "", "v.storage[n+1]=17;", "v.storage[n+1]", false),
        ("", "", "v.storage[n+1]=17;", "v.storage[1]", false),
        ("", "", "v.storage[v.last]=17;", "v.storage.n", true),
        ("", "", "v.storage[n+1]=v.last;", "v.storage.n", true),
        ("", "", "v.storage[v.last]=v.last;", "v.storage.n", true),
        ("", "", "v.storage[v.last]=17;", "v.storage[v.last]", false),
        ("", "", "v.storage[v.last]=v.last;", "v.storage[1]", false),
    ] {
        let change = |text: &str| text.replace("b[1]=17;", before)
            .replace("v.storage = b;", &format!("v.storage = b; {after}"))
            .replace("console.log(", &format!("{outside} console.log("))
            .replace("print(", &format!("{outside} print("))
            .replace("(v.storage.n)", &format!("({observe})"));
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&change(js), "write.mjs").unwrap(), stage),
            (compiler::compile_chunk(change(lua).as_bytes(), "write.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("write.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let body = solved[0].as_ref().unwrap();
            let writes: Vec<_> = program.function(0).instructions().enumerate()
                .filter(|(_, ins)| ins.op() == Op::SetIndex)
                .map(|(pc, _)| matches!(body.before[pc].as_ref().unwrap().effect, Some(Effect::Virtual)))
                .collect();
            let added = [before, after, outside].iter().map(|s| s.matches("]=").count()).sum::<usize>();
            assert_eq!(writes.len(), 2 + added);
            assert!(writes[2..].iter().all(|&removed| removed == retired), "{before} {after} {outside} {observe} {writes:?}");
        }
    }
}

#[test]
fn capacity_carrier_requires_an_unobserved_sibling_assignment() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let source = include_str!("../../../quench-bench/primitives/cd/copy_factory_counter.lua");
    for (assignment, retired) in [
        ("v.last=17;", true),
        ("v.last=v.last+1;", true),
        ("v.last=v.last-1;", true),
        ("v.last=n+2;", true),
        ("v.last=17; print(v.last);", false),
        ("v.storage=a;", false),
        ("local function value() print(71); return 17 end v.last=value();", false),
    ] {
        let code = source.replace("v.last=17;", assignment);
        let program = compiler::compile_chunk(code.as_bytes(), "counter.lua").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("counter.lua", Vec::new()), "_G");
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let body = solved[0].as_ref().unwrap();
        let copy = program.function(0).instructions().enumerate()
            .filter(|(_, ins)| ins.op() == Op::SetIndex).nth(1).unwrap().0;
        assert_eq!(matches!(body.before[copy].as_ref().unwrap().effect, Some(Effect::Virtual)),
            retired, "{assignment}");
    }
}

#[test]
fn private_literal_range_stops_at_a_loop_carried_write() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let source = include_str!("../../../quench-bench/primitives/cd/copy_factory_step.lua");
    for repeated in [false, true] {
        let code = if repeated {
            source.replace("v.last=v.last+1;", "for i=1,n do v.last=v.last+1 end")
        } else {
            source.to_owned()
        };
        let program = compiler::compile_chunk(code.as_bytes(), "step.lua").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("step.lua", Vec::new()), "_G");
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let body = solved[0].as_ref().unwrap();
        let (pc, add) = program.function(0).instructions().enumerate()
            .filter(|(_, ins)| ins.op() == Op::Binary).last().unwrap();
        let input = body.before[pc].as_ref().unwrap().slots[add.register_b().index()];
        let range = input.ty.int_range();
        if repeated {
            // With n=5 the final iteration reads 10. An unknown range is safe.
            assert!(range.is_none_or(|r| r.min <= 4 && r.max >= 10), "{range:?}");
        } else {
            assert_eq!(range.map(|r| (r.min, r.max)), Some((4, 6)));
        }
    }
}

#[test]
fn private_publication_requires_a_dead_destination_and_buffer() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_factory_observe.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_factory_observe.lua");
    let append_js = include_str!("../../../quench-bench/primitives/cd/copy_factory_append.js");
    let append_lua = include_str!("../../../quench-bench/primitives/cd/copy_factory_append.lua");
    for (js, lua, extra, result, retired) in [
        (js, lua, "", "v.last", true),
        (js, lua, "", "v.storage[n-1]", false),
        (js, lua, "v.saved = b;", "v.saved[n-1]", false),
        (append_js, append_lua, "", "v.last", true),
        (append_js, append_lua, "", "v.storage[n-1]", false),
        (append_js, append_lua, "v.saved = b;", "v.saved[n-1]", false),
    ] {
        let observe = |text: &str| text.replace("v.storage = b;", &format!("v.storage = b; {extra}"))
            .replace("(v.last)", &format!("({result})"));
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&observe(js), "observe.mjs").unwrap(), stage),
            (compiler::compile_chunk(observe(lua).as_bytes(), "observe.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("observe.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let body = solved[0].as_ref().unwrap();
            let copy = program.function(0).instructions().enumerate()
                .filter(|(_, ins)| ins.op() == Op::SetIndex).nth(1).unwrap().0;
            let effect = body.before[copy].as_ref().unwrap().effect;
            assert_eq!(matches!(effect, Some(Effect::Virtual)), retired, "{extra} {result} {effect:?}");
        }
    }
}

#[test]
fn capacity_proof_crosses_only_an_unreachable_replacement() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/copy_factory_empty.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/copy_factory_empty.lua");
    for varying in [false, true] {
        // With a live replacement, 4 > 3 but 6 <= 10. The second
        // comparison must retain both paths even though the bounds overlap.
        let (js, lua) = if varying {
            (js.replace("v.storage === null", "n > 3").replace("} else if", "} if"),
             lua.replace("v.storage == nil", "n > 3").replace("elseif", "end if"))
        } else {
            (js.to_owned(), lua.to_owned())
        };
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js, "guard.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.as_bytes(), "guard.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("guard.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let body = solved[0].as_ref().unwrap();
            let mut comparisons = program.function(0).instructions().enumerate()
                .skip_while(|(_, ins)| ins.op() != Op::SetIndex)
                .filter(|(_, ins)| ins.op() == Op::JumpBinaryFalse);
            let (pc, _) = comparisons.nth(1).unwrap();
            let effect = body.before[pc].as_ref().unwrap().effect;
            assert_eq!(matches!(effect, Some(Effect::Branch(_))), !varying, "{effect:?}");
            if !varying { assert!(matches!(effect, Some(Effect::Branch(false)))); }
        }
    }
}

#[test]
fn private_child_identity_survives_explicit_initialization() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet, storage_facts::StorageFacts,
    };

    // Record literals can be built in one step. Exercise the empty
    // allocation followed by a separate field store explicitly.
    let source = r#"
        local n = arg[1] and 5 or 3
        local a = {}
        a.n = n
        local v = {storage=a,last=n+1}
        local function add(v,elem) return v.storage.n end
        print(add(v,17))
    "#;
    let program = compiler::compile_chunk(source.as_bytes(), "child.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let mut stage = Abstract::bare_host(&LuaHost::new("child.lua", Vec::new()), "_G");
    let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
    let storage = StorageFacts::of(&set, &stage, &solved).unwrap();
    let root = solved[0].as_ref().unwrap();
    let callee = solved.iter().skip(1).flatten().next().unwrap();
    let mut reads = callee.before.iter().flatten().filter_map(|row| match row.effect {
        Some(Effect::Field { base, atom, .. }) => Some((stage.sites(base.value), atom)),
        _ => None,
    });
    let (&[parent], storage_key) = reads.next().unwrap() else { panic!("expected one owner") };
    let (&[child], n) = reads.next().unwrap() else { panic!("expected one buffer") };
    assert!(root.before.iter().flatten().any(|row| matches!(row.effect, Some(Effect::EmptyRecord(id)) if id == child)));
    assert!(storage.word_held(parent, storage_key));
    assert!(storage.word_held(child, n));
}

#[test]
fn fused_direct_call_distinguishes_result_from_call_inputs() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        Arguments, abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };
    let source = include_str!("../../../quench-bench/primitives/cd/record_visit.lua");
    let program = compiler::compile_chunk(source.as_bytes(), "visit.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let mut stage = Abstract::bare_host(&LuaHost::new("visit.lua", Vec::new()), "_G");
    let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
    let (mut row, dst) = solved.iter().flatten().find_map(|body| {
        program.function(body.source as usize).instructions().enumerate().find_map(|(pc, ins)| {
            let row = body.before[pc].as_ref()?;
            (ins.returns_from_frame() && matches!(row.effect, Some(Effect::Direct(_))))
                .then(|| (row.clone(), ins.result_register()))
        })
    }).unwrap();
    let input = row.slots[dst.index()];
    let output = row.returned.as_ref().unwrap().slots[dst.index()];
    assert_ne!(input.ty, output.ty);
    assert_eq!(row.read_slot(dst), Some(output));

    // A composed argument window can introduce a read of the old value.
    row.arguments = Some(Arguments::Window { first: dst, count: 1 });
    assert_eq!(row.read_slot(dst), Some(input));
}

#[test]
fn unused_index_and_fused_field_return_have_distinct_read_points() {
    use quench_runtime::{
        bytecode::Op,
        staged::{
            abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
            abstract_stage::Abstract, program_set::ProgramSet,
        },
    };
    let source = include_str!("../../../quench-bench/primitives/cd/call_unused_read.js");
    let program = Engine::specialize_module(source, "unused.mjs").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let mut stage = Abstract::default();
    stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
    let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
    let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
    let body = solved[2].as_ref().unwrap();
    let f = program.function(body.source as usize);
    let pc = f.instructions().position(|i| i.op() == Op::GetIndex).unwrap();
    assert!(matches!(body.before[pc].as_ref().unwrap().effect, Some(Effect::Virtual)));

    let (pc, ins) = f.instructions().enumerate()
        .find(|(_, i)| i.op() == Op::GetField && i.returns_from_frame()).unwrap();
    let row = body.before[pc].as_ref().unwrap();
    let dst = ins.result_register();
    assert_ne!(row.slots[dst.index()].ty, body.returned.ty);
    assert_eq!(row.read_slot(dst), Some(body.returned));
    assert_eq!(row.read_slot(ins.register_b()), Some(row.slots[ins.register_b().index()]));
}

#[test]
fn replacement_write_is_live_for_element_and_border_reads() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let source = include_str!("../../../quench-bench/primitives/cd/call_fill.lua");
    for (result, unused) in [("v.last", true), ("v.storage[1]", false), ("#v.storage", false)] {
        let text = source.replace("return v.last;", &format!("return {result};"));
        let program = compiler::compile_chunk(text.as_bytes(), "fill.lua").unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("fill.lua", Vec::new()), "_G");
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let body = solved[2].as_ref().unwrap();
        let pc = program.function(body.source as usize).instructions()
            .position(|ins| ins.op() == Op::SetIndex).unwrap();
        let effect = body.before[pc].as_ref().unwrap().effect;
        assert_eq!(matches!(effect, Some(Effect::Virtual)), unused, "{result}");
    }
}

#[test]
fn private_copy_retires_both_cells_only_without_a_reader() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    for (js, lua) in [
        (include_str!("../../../quench-bench/primitives/cd/call_copy.js"),
         include_str!("../../../quench-bench/primitives/cd/call_copy.lua")),
        (include_str!("../../../quench-bench/primitives/cd/call_copy_loop.js"),
         include_str!("../../../quench-bench/primitives/cd/call_copy_loop.lua")),
    ] {
        for (result, unused) in [("v.last", true), ("v.storage[1]", false)] {
            let change = |src: &str| src.replace("return v.last;", &format!("return {result};"));
            let js = change(js);
            let lua = change(lua);
            let mut stage = Abstract::default();
            stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
            for (program, mut stage) in [
                (Engine::specialize_module(&js, "copy.mjs").unwrap(), stage),
                (compiler::compile_chunk(lua.as_bytes(), "copy.lua").unwrap(),
                    Abstract::bare_host(&LuaHost::new("copy.lua", Vec::new()), "_G")),
            ] {
                let set = ProgramSet::new(vec![&program]).unwrap();
                let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
                let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
                let body = solved[2].as_ref().unwrap();
                let f = program.function(body.source as usize);
                for op in [Op::GetIndex, Op::SetIndex] {
                    let pc = f.instructions().position(|ins| ins.op() == op).unwrap();
                    let effect = body.before[pc].as_ref().unwrap().effect;
                    assert_eq!(matches!(effect, Some(Effect::Virtual)), unused, "{op:?} {result}");
                }
            }
        }
    }
}

#[test]
fn argument_counter_survives_only_independent_loop_effects() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let src = include_str!("../../../quench-bench/primitives/cd/call_copy_advance.lua");
    for (statement, preserved) in [
        ("b[i]=v.storage[i];", true),
        ("b[i]=17;", true),
        ("local t=v; t.last=31;", false),
        ("if i==2 then v.last=42 end;", false),
    ] {
        let text = src.replace("b[i]=v.storage[i];", statement);
        let program = compiler::compile_chunk(text.as_bytes(), "advance.lua").unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("advance.lua", Vec::new()), "_G");
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let body = solved[2].as_ref().unwrap();
        let (pc, add) = program.function(body.source as usize).instructions().enumerate()
            .filter(|(_, ins)| ins.op() == Op::Binary).last().unwrap();
        let input = body.before[pc].as_ref().unwrap().slots[add.register_b().index()];
        let bounds = input.ty.int_range().map(|r| (r.min, r.max));
        assert_eq!(bounds == Some((4, 6)), preserved, "{statement} {bounds:?}");
    }
}

#[test]
fn append_index_requires_a_preserved_argument_through_the_backedge() {
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let src = include_str!("../../../quench-bench/primitives/cd/call_copy_append.js");
    for (statement, preserved) in [
        ("b[i]=v.storage[i];", true),
        ("let t=v; t.last=31;", false),
        ("if(i===2)v.last=42;", false),
    ] {
        let text = src.replace("b[i]=v.storage[i];", statement);
        let program = Engine::specialize_module(&text, "append.mjs").unwrap();
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let body = solved[2].as_ref().unwrap();
        let (pc, write) = program.function(body.source as usize).instructions().enumerate()
            .filter(|(_, ins)| ins.op() == Op::SetIndex).last().unwrap();
        let input = body.before[pc].as_ref().unwrap().slots[write.register_c().index()];
        let bounds = input.ty.int_range().map(|r| (r.min, r.max));
        assert_eq!(bounds == Some((4, 6)), preserved, "{statement} {bounds:?}");
    }
}

#[test]
fn last_write_requires_an_uninterrupted_inverse_step() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/call_copy_readback.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/call_copy_readback.lua");
    for (pattern, replacement, forwarded) in [
        ("add(v,17)", "add(v,n+17)", true),
        ("add(v,17)", "add(v,n+2147483644)", false),
        ("17", "31", true),
        ("v.last-1", "v.last-2", false),
        ("v.last+1", "v.last+2", false),
        ("add(v,17)", "add(v,17); v.storage[v.last-1]=29", false),
        ("add(v,17)", "add(v,17); v.storage=alloc(9)", false),
    ] {
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js.replace(pattern, replacement), "readback.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.replace(pattern, replacement).as_bytes(), "readback.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("readback.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            let body = solved[0].as_ref().unwrap();
            let (pc, _) = program.function(0).instructions().enumerate()
                .filter(|(_, ins)| ins.op() == Op::GetIndex).last().unwrap();
            let effect = body.before[pc].as_ref().unwrap().effect;
            if replacement == "add(v,n+17)" {
                assert!(matches!(effect, Some(Effect::Alias(_))), "{effect:?}");
                assert!(matches!(body.before[pc - 1].as_ref().unwrap().effect, Some(Effect::Sum(_))));
            } else if forwarded {
                assert!(matches!(effect, Some(Effect::Constant(v)) if v.as_int() == Some(31)), "{effect:?}");
            } else {
                assert!(!matches!(effect, Some(Effect::Sum(_)))
                    && !matches!(effect, Some(Effect::Constant(v)) if v.as_int() == Some(17)),
                    "{replacement} {effect:?}");
            }
        }
    }
}

#[test]
fn record_argument_store_retires_only_without_a_reader() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::bytecode::Op;
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Effect, Slot}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let js = include_str!("../../../quench-bench/primitives/cd/call_copy_record.js");
    let lua = include_str!("../../../quench-bench/primitives/cd/call_copy_record.lua");
    for (read, unused) in [
        ("v.last", true), ("e.x", true),
        ("v.storage[v.last-1].x", true), ("v.storage[v.last-2].x", false),
    ] {
        let mut stage = Abstract::default();
        stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
        for (program, mut stage) in [
            (Engine::specialize_module(&js.replace("log(v.last)", &format!("log({read})")), "store.mjs").unwrap(), stage),
            (compiler::compile_chunk(lua.replace("print(v.last)", &format!("print({read})")).as_bytes(), "store.lua").unwrap(),
                Abstract::bare_host(&LuaHost::new("store.lua", Vec::new()), "_G")),
        ] {
            let set = ProgramSet::new(vec![&program]).unwrap();
            let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
            let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
            if read.starts_with("v.storage") {
                let caller = solved[0].as_ref().unwrap();
                let (load, _) = program.function(0).instructions().enumerate()
                    .filter(|(_, ins)| ins.op() == Op::GetIndex).last().unwrap();
                let result = caller.before[load].as_ref().unwrap().effect;
                assert_eq!(matches!(result, Some(Effect::Alias(_))), unused, "{read} {result:?}");
            }
            let body = solved[2].as_ref().unwrap();
            let (pc, _) = program.function(body.source as usize).instructions().enumerate()
                .filter(|(_, ins)| ins.op() == Op::SetIndex).last().unwrap();
            let effect = body.before[pc].as_ref().unwrap().effect;
            assert_eq!(matches!(effect, Some(Effect::Virtual)), unused, "{read} {effect:?}");
        }
    }
}

#[test]
fn zero_result_count_requires_every_direct_caller_to_discard_it() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::staged::{
        abstract_frame::{AbstractFrame, Slot}, abstract_program, abstract_stage::Abstract,
        program_set::ProgramSet,
    };

    for (caller, other, discard) in [
        ("leaf()", "", true),
        ("local y=leaf() return y", "", true),
        ("return leaf()", "", false),
        ("local function relay() return leaf() end relay()", "", true),
        ("local function relay() return leaf() end return relay()", "", false),
        ("local function relay() return leaf() end relay()", "leaf()", false),
        ("leaf() assert(arg[1], 'message')", "", false),
        ("leaf()", "local function forward() return leaf() end forward()", false),
    ] {
        let source = format!(
            "local function leaf() end local function use() {caller} end use() {other} assert(arg[1], 'missing')"
        );
        let program = compiler::compile_chunk(source.as_bytes(), "count.lua").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("count.lua", Vec::new()), "_G");
        let entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        assert!(solved[1].is_some());
        assert_eq!(stage.unobserved_return_count(1), discard, "{source}");
    }
}

#[test]
fn exact_unary_result_subtype_reaches_the_callee() {
    use quench_lua::{compiler, stdlib::LuaHost};
    use quench_runtime::Value;
    use quench_runtime::staged::{
        Constant, abstract_frame::{AbstractFrame, Slot, constant_word}, abstract_program,
        abstract_stage::Abstract, program_set::ProgramSet,
    };

    let float = constant_word(Constant::untyped(Value::from_float_bits64(1.5f64.to_bits()))).0.points;
    for (expr, guaranteed) in [
        ("math.sin(n)", true),
        ("math.cos(n)", true),
        ("math.sqrt(n)", true),
        ("math.abs(n / 2)", true),
        ("math.abs(n)", false),
        ("math.floor(n / 2)", false),
        ("math.ceil(n / 2)", false),
        ("arg[1] and 13.5 or n", false),
    ] {
        let source = include_str!("../../../quench-bench/primitives/cd/float_relay.lua").replace("n / 2", expr);
        let program = compiler::compile_chunk(source.as_bytes(), "float.lua").unwrap();
        let mut stage = Abstract::bare_host(&LuaHost::new("float.lua", Vec::new()), "_G");
        let set = ProgramSet::new(vec![&program]).unwrap();
        let entry = AbstractFrame::entry(set.record(0), Slot::ANY);
        let solved = abstract_program::project(&mut stage, &program, set.context(0), (0, entry));
        let scale = solved[1].as_ref().unwrap();
        let input = scale.before[0].as_ref().unwrap().slots[0];
        assert_eq!(input.value.points == float, guaranteed, "{expr}");
    }
}
