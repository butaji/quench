//! The primary word alone cannot distinguish zero results from one nil.
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::staged::abstract_flow::{Count, Solved};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext, abstract_program};
use quench_runtime::{ValueType, typed_ir::{Lattice, Type}};

const NIL: Type = Type::language(ValueType::Undefined);

fn project(source: &str) -> Vec<Option<Solved>> {
    let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
    let constants = |i| staged::Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::bare_host(&LuaHost::new("returns.lua", Vec::new()), "_G");
    let entry = AbstractFrame::entry(program.function(0), Slot::ANY);
    abstract_program::project(&mut stage, &program, context, (0, entry))
}

#[test]
fn private_argument_ranges_join_in_either_order_and_stabilize() {
    use quench_runtime::staged::abstract_bindings::Stored;
    let bodies = project(include_str!("../../../quench-bench/primitives/cd/call_counter_grow.lua"));
    let mut entries = bodies.iter().flatten().filter_map(|body| {
        let entry = body.entries.first()?.as_ref()?;
        let field = entry.stored.iter().find(|fact| matches!(fact, Stored::ArgumentField(_)))?;
        let mut frame = AbstractFrame::new(0, Slot::ANY);
        frame.stored.extend([*field]);
        Some(frame)
    });
    let a = entries.next().unwrap();
    let b = entries.next().unwrap();
    assert_ne!(a.stored, b.stored);
    let mut stage = Abstract::default();
    let mut ab = a.clone();
    let mut ba = b.clone();
    assert!(ab.join(&mut stage, &b));
    assert!(ba.join(&mut stage, &a));
    assert_eq!(ab.stored, ba.stored);
    assert_eq!(ab.stored.len(), 1);
    assert!(!ab.join(&mut stage, &a));
    assert!(!ab.join(&mut stage, &b));
    assert!(ab.join(&mut stage, &AbstractFrame::new(0, Slot::ANY)));
    assert!(ab.stored.is_empty());
}

#[test]
fn factory_reuse_preserves_the_same_counter_range_as_independent_factories() {
    let shared = include_str!("../../../quench-bench/primitives/cd/call_counter_grow.lua")
        .replace("print(v.last)", "return v.last");
    let independent = format!(
        "local function first(n) local t={{}} t.n=n return t end\n{}",
        shared.replace("local a = alloc(n)", "local a = first(n)")
    );
    for source in [shared, independent] {
        let bodies = project(&source);
        let range = bodies[0].as_ref().unwrap().returned.ty.int_range().unwrap();
        assert_eq!((range.min, range.max), (6, 8));
    }
}

#[test]
fn offset_comparisons_require_the_same_input_and_no_overflow() {
    use quench_runtime::bytecode::Op;
    for (inputs, test, taken) in [
        ("local n = arg[1] and 5 or 3", "n + 1 > n", Some(false)),
        ("local n = arg[1] and 5 or 3", "n <= n - 1", Some(true)),
        ("local n = arg[1] and 5 or 3", "8 - n > n", None),
        ("local n = arg[1] and 5 or 3 local a = {} local v = {a=a, last=n+1}", "v.last > n", Some(false)),
        ("local n = arg[1] and 5 or 3 local v = {last=n+1, other=2} v.last=4", "v.last > n", None),
        ("local n = arg[1] and 5 or 3 local v = {last=n+1, other=2} n=4", "v.last > n", None),
        ("local n = arg[1] and 5 or 3 local m = arg[2] and 5 or 3", "m + 1 > n", None),
        ("local n = arg[1] and 2147483647 or 2147483645", "n + 1 > n", None),
    ] {
        let source = format!("{inputs}\nif {test} then print(17) else print(29) end");
        let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
        let pc = program.function(0).instructions().position(|i| i.op() == Op::JumpBinaryFalse).unwrap();
        let bodies = project(&source);
        let effect = bodies[0].as_ref().unwrap().before[pc].as_ref().unwrap().effect;
        let actual = if let Some(Effect::Branch(b)) = effect { Some(b) } else { None };
        assert_eq!(actual, taken, "{source}");
    }
}

fn applied(bodies: &[Option<Solved>]) -> Vec<u16> {
    let rows = &bodies[0].as_ref().unwrap().before;
    let mut counts = Vec::new();
    for pair in rows.windows(2) {
        if let Some(arguments) = pair[1].as_ref().and_then(|row| row.arguments) {
            let effect = pair[0].as_ref().and_then(|row| row.effect);
            assert!(matches!(effect, Some(Effect::Pack(Some(window))) if window == arguments));
            counts.push(arguments.count());
        }
    }
    counts
}

#[test]
fn zero_results_drop_the_last_register_and_one_nil_keeps_it() {
    for (tail, count, expected) in [("return", Count::Zero, 1), ("return nil", Count::One, 2)] {
        let bodies = project(&format!(
            "local function f() {tail} end
             local function g(a,b) return a end
             g('prefix', f())"
        ));
        let callee = bodies[1].as_ref().unwrap();
        assert_eq!(callee.count, count);
        assert_eq!(callee.returned.ty, NIL);
        let root = bodies[0].as_ref().unwrap();
        assert_eq!(root.returned.ty, callee.returned.ty);
        assert_eq!(applied(&bodies), [expected]);
    }
}

#[test]
fn specialized_callees_keep_zero_returns_and_the_reserved_nil_word() {
    let bodies = project("local function emit(value) print(value) end emit('a') emit('b')");
    let mut versions = 0;
    for body in bodies.iter().flatten() {
        assert_eq!(body.count, Count::Zero);
        assert_eq!(body.returned.ty, NIL);
        versions += usize::from(body.source == 1);
    }
    assert_eq!(versions, 2);
}

#[test]
fn an_identical_primary_word_does_not_hide_a_dynamic_count() {
    let bodies = project(
        "local function f() if arg[1] then return end return nil end
         local function g(a,b) return a end
         g('prefix', f())",
    );
    assert_eq!(bodies[1].as_ref().unwrap().count, Count::Dynamic);
    assert!(applied(&bodies).is_empty());
}

#[test]
fn tail_calls_forward_the_count_and_nested_calls_keep_separate_windows() {
    let bodies = project(
        "local function first() return 'word' end
         local function forward() return first() end
         local function use(a,b) return b end
         print(use('prefix', forward()))",
    );
    assert_eq!(bodies[2].as_ref().unwrap().count, Count::One);
    assert_eq!(applied(&bodies), [2, 1]);
}

#[test]
fn extra_results_cannot_be_erased_as_one() {
    let bodies = project(
        "local function f() return 'first','second' end
         local function g(a,b) print(b) end
         g(f())",
    );
    assert!(applied(&bodies).is_empty());
}

#[test]
fn declared_text_decides_the_comparison_before_calls_are_resolved() {
    let bodies = project("if _VERSION < 'Lua 5.3' then missing() else print(_VERSION) end");
    let effects: Vec<_> = bodies[0]
        .as_ref()
        .unwrap()
        .before
        .iter()
        .flatten()
        .filter_map(|row| row.effect)
        .collect();
    assert!(effects.iter().any(|row| matches!(row, Effect::Literal(_))));
    assert!(
        effects
            .iter()
            .any(|row| matches!(row, Effect::Branch(true)))
    );
    assert!(effects.iter().any(|row| matches!(row, Effect::Line)));
    assert!(!effects.iter().any(|row| matches!(row, Effect::Callee(_))));
}

#[test]
fn an_overridden_global_does_not_retain_its_host_literal() {
    for write in [
        "_VERSION = 'Lua 5.1'",
        "local t = _G; t._VERSION = 'Lua 5.1'",
        "_G[arg[1]] = 'Lua 5.1'",
    ] {
        let bodies = project(&format!("{write}; return _VERSION"));
        let mut rows = bodies[0].as_ref().unwrap().before.iter().flatten();
        assert!(
            !rows.any(|row| matches!(row.effect, Some(Effect::Literal(_)))),
            "{write}"
        );
    }
}

#[test]
fn a_compiled_literal_passes_through_a_single_result_assertion() {
    let bodies =
        project("local f = assert(load('return function(a) return a end'))(); return f(3)");
    let rows = bodies[0]
        .as_ref()
        .unwrap()
        .before
        .iter()
        .flatten()
        .filter_map(|row| row.effect)
        .collect::<Vec<_>>();
    assert!(rows.iter().any(|e| matches!(e, Effect::Virtual)));
    assert!(rows.iter().any(|e| matches!(e, Effect::Alias(_))));
    assert_eq!(
        rows.iter()
            .filter(|e| matches!(e, Effect::Direct(_)))
            .count(),
        2
    );
    assert_eq!(applied(&bodies), [1]);
}

#[test]
fn only_proven_single_results_can_be_forwarded() {
    for source in [
        "return assert(false)",
        "return assert(true, 2)",
        "return load(arg[1])",
        "return load('bad chunk %')",
        "return load('return x', 'name', 't', {})",
        "load = function() return nil end; return load('return 1')",
    ] {
        let bodies = project(source);
        let mut rows = bodies[0].as_ref().unwrap().before.iter().flatten();
        assert!(
            !rows.any(|row| matches!(row.effect, Some(Effect::Alias(_) | Effect::Virtual))),
            "{source}"
        );
    }
}

#[test]
fn every_chunk_activation_initializes_its_own_environment() {
    let bodies = project("local f = assert(load(\"print('loaded')\")); f(); f()");
    let rows = bodies
        .iter()
        .flatten()
        .filter(|body| body.source != 0)
        .flat_map(|body| body.before.iter().flatten());
    assert!(
        rows.into_iter()
            .any(|row| matches!(row.effect, Some(Effect::Line)))
    );
}

fn effects(body: &Solved) -> impl Iterator<Item = Effect> + '_ {
    body.before.iter().flatten().filter_map(|row| row.effect)
}

#[test]
fn a_protected_failure_only_returns_through_its_handler() {
    let bodies = project(
        "local function fail(k) error(k) end
         local ok = pcall(fail, 'str')
         if ok then missing() else print('caught') end",
    );
    let entry = bodies[0].as_ref().unwrap();
    assert!(effects(entry).any(|row| matches!(row, Effect::Line)));
    assert!(!effects(entry).any(|row| matches!(row, Effect::Callee(_))));
    let fail = bodies
        .iter()
        .flatten()
        .find(|body| body.source == 1)
        .unwrap();
    assert!(effects(fail).any(|row| matches!(row, Effect::Abrupt(_))));
    assert_eq!(fail.count, Count::Pending);
    assert_eq!(fail.returned, Slot::UNSET);
}

#[test]
fn installed_bodies_forward_the_rest_window_after_fixed_arguments() {
    for call in ["pcall(key, 'named')", "xpcall(key, handler, 'named')"] {
        let bodies = project(&format!(
            "local function key(k) return k end
             local function handler(e) return e end
             return {call}"
        ));
        let key = bodies
            .iter()
            .flatten()
            .find(|body| body.source == 1)
            .unwrap();
        assert_eq!(key.count, Count::One);
        assert_eq!(key.returned.ty, Type::language(ValueType::String));
    }
}

#[test]
fn a_data_literal_can_inherit_an_unshadowed_method() {
    let bodies = project(
        "local parent = { label = 'base' }
         function parent:read() return 7 end
         local child = { label = 'derived' }
         setmetatable(child, { __index = parent })
         return child:read()",
    );
    let entry = bodies[0].as_ref().unwrap();
    assert!(effects(entry).any(|row| matches!(row, Effect::Alias(_))));
    assert!(effects(entry).any(|row| matches!(row, Effect::Direct(_))));
    let range = entry.returned.ty.int_range().unwrap();
    assert_eq!((range.min, range.max), (7, 7));
}

#[test]
fn a_closure_captures_initialization_but_still_observes_later_writes() {
    let bodies = project(
        "local function factory()
             local n = 7
             local function read() return n end
             n = 9
             return read
         end
         return factory()()",
    );
    let range = bodies[0].as_ref().unwrap().returned.ty.int_range().unwrap();
    assert!(range.min <= 7 && range.max >= 9);
}

#[test]
fn sequence_length_preserves_private_fields_and_respects_hooks() {
    for operand in ["{}", "'hello'", "{label = 'ok'}"] {
        let bodies = project(&format!("local t = {operand} return #t"));
        assert_eq!(bodies[0].as_ref().unwrap().returned.ty, Type::NUMBER);
    }
    let bodies = project("local t = {} t.x = 7 local n = #t return t.x");
    assert_eq!(
        bodies[0]
            .as_ref()
            .unwrap()
            .returned
            .ty
            .int_range()
            .unwrap()
            .min,
        7
    );
    let bodies =
        project("local t = {} setmetatable(t, {__len = function() return 'word' end}) return #t");
    assert_eq!(bodies[0].as_ref().unwrap().returned.ty, Type::ANY);
}

#[test]
fn sequence_concat_only_shares_compatible_number_spellings() {
    for (rhs, shared) in [("'b'", true), ("12", true), ("1.5", false)] {
        let bodies = project(&format!("local x = {rhs} return 'a' .. x"));
        let entry = bodies[0].as_ref().unwrap();
        assert_eq!(entry.returned.ty, Type::language(ValueType::String));
        assert_eq!(
            effects(entry).any(|row| matches!(row, Effect::Concatenate(_))),
            shared
        );
    }
    let bodies = project("local t = {} return 'a' .. t");
    assert_eq!(bodies[0].as_ref().unwrap().returned.ty, Type::ANY);
}

#[test]
fn an_optional_inherited_method_keeps_its_target_without_a_direct_call() {
    let bodies = project(
        "local p = {}
         if arg[1] then function p:read() return 11 end end
         local t = {}
         setmetatable(t, {__index = p})
         return t:read()",
    );
    let entry = bodies[0].as_ref().unwrap();
    assert!(!effects(entry).any(|row| matches!(row, Effect::Direct(_))));
    assert!(effects(entry).any(|row| matches!(row, Effect::Callee(_))));
    let range = entry.returned.ty.int_range().unwrap();
    assert_eq!((range.min, range.max), (11, 11));
}

#[test]
fn typed_keys_stop_at_the_table_and_distinguish_numeric_spellings() {
    let bodies = project("local t = {} t[1] = 7 t['1'] = 'text' return t['1']");
    let entry = bodies[0].as_ref().unwrap();
    assert_eq!(entry.returned.ty, Type::language(ValueType::String));
    for key in ["length", "map", "toString"] {
        let bodies = project(&format!("local t = {{}} return t.{key}"));
        assert_eq!(bodies[0].as_ref().unwrap().returned.ty, NIL);
    }
    let bodies = project("local t = {} t[1] = 7 return t[arg[1]]");
    assert_eq!(bodies[0].as_ref().unwrap().returned.ty, Type::NUMBER.join(NIL));
}

#[test]
fn a_literal_field_precedes_delegation_until_a_nil_store() {
    for (write, exact) in [("", true), ("t.n = nil", false)] {
        let bodies = project(&format!(
            "local base = {{ n = 'fallback' }}
             local t = {{ n = 7 }}
             setmetatable(t, {{ __index = base }})
             {write}
             return t.n"
        ));
        let range = bodies[0].as_ref().unwrap().returned.ty.int_range();
        assert_eq!(range.is_some(), exact);
    }
}

#[test]
fn a_static_second_result_survives_tail_calls_and_discarded_extras() {
    use quench_runtime::staged::abstract_flow::Extra;
    let bodies = project(
        "local function produce(a,b) return a,b,'unused' end
         local function forward() return produce(7,12) end
         local x,y = forward()
         return y",
    );
    for index in [1, 2] {
        let body = bodies[index].as_ref().unwrap();
        assert_eq!(body.count, Count::Multiple(Some(Extra::Integer(12))));
    }
    let entry = bodies[0].as_ref().unwrap();
    let range = entry.returned.ty.int_range().unwrap();
    assert_eq!((range.min, range.max), (12, 12));
    assert!(effects(entry).any(|row| matches!(row, Effect::Constant(_))));
    assert!(effects(bodies[1].as_ref().unwrap()).any(|row| matches!(row, Effect::Alias(_))));
}

#[test]
fn conflicting_second_results_and_pack_consumers_keep_the_window() {
    let bodies = project(
        "local function pair() if arg[1] then return 1,'a' end return 1,'b' end
         local x,y = pair() return y",
    );
    let pair = bodies[1].as_ref().unwrap();
    assert_eq!(pair.count, Count::Multiple(None));
    assert!(effects(pair).any(|row| matches!(row, Effect::ReturnWindow { .. })));
    let bodies = project("local function pair() return 1,2 end print(pair())");
    assert!(applied(&bodies).is_empty());
    assert!(
        effects(bodies[1].as_ref().unwrap()).any(|row| matches!(row, Effect::ReturnWindow { .. }))
    );
}

#[test]
fn missing_second_results_never_reuse_an_earlier_extra() {
    for tail in ["return", "return nil", "return 7", "return 7,nil"] {
        let bodies = project(&format!(
            "local function a() return 1,2 end
             local function b() {tail} end
             local i,j = a()
             local x,y = b()
             return y"
        ));
        assert_eq!(bodies[0].as_ref().unwrap().returned.ty, NIL);
    }
}

#[test]
fn a_fused_return_observes_the_destination_after_the_call() {
    let bodies = project(
        "local function f() return 7,12 end
         local x,y = f()
         return x",
    );
    let body = bodies[1].as_ref().unwrap();
    let before = body
        .before
        .iter()
        .flatten()
        .find(|row| row.returned.is_some())
        .unwrap();
    let after = before.returned.as_deref().unwrap();
    let Some(Effect::Alias(source)) = before.effect else {
        panic!("expected a scalar return")
    };
    let changed = (0..after.slots.len())
        .filter(|&i| before.slots[i] != after.slots[i])
        .collect::<Vec<_>>();
    assert_eq!(changed.len(), 1);
    assert_eq!(after.slots[changed[0]], before.slots[source.index()]);
    assert_eq!(after.slots[changed[0]], body.returned);
}

#[path = "projected_calls/numerals.rs"]
mod numerals;

#[path = "projected_calls/globals.rs"]
mod globals;

#[path = "projected_calls/sequences.rs"]
mod sequences;

#[test]
fn unknown_calls_can_retain_arguments_and_receivers() {
    use staged::int32_facts::Demand;
    use staged::lifetime::Placed;
    use staged::region_facts::RegionFacts;

    for (body, expected) in [
        ("return f(a, {n=2})", vec![true, true]),
        ("f(a) return 1", vec![true]),
        ("return a:method()", vec![true]),
        ("return 1", vec![false]),
    ] {
        let source = format!("return function(f) local a={{n=1}} {body} end");
        let program = compiler::compile_chunk(source.as_bytes(), "escape.lua").unwrap();
        let function = program.function(1);
        let code = function.instructions().collect::<Vec<_>>();
        for demand in [Demand::Frame, Demand::Operands] {
            let (_, columns) = RegionFacts::solve_open(
                (function, 1), DecodeContext::EMPTY, &code, false, demand,
            );
            let collected = code.iter().enumerate()
                .filter(|(_, ins)| ins.op() == quench_runtime::bytecode::OBJECT_LITERAL_ROW)
                .map(|(pc, _)| match columns.at(1, pc as u32) {
                    None | Some(Placed::Heap(_)) => true,
                    Some(Placed::Region(_)) => false,
                    other => panic!("unexpected placement {other:?}"),
                })
                .collect::<Vec<_>>();
            assert_eq!(collected, expected, "{source}");
        }
    }
}

#[path = "projected_calls/repeated.rs"]
mod repeated;
#[path = "projected_calls/payload.rs"]
mod payload;

#[test]
fn replay_of_nested_field_updates_can_reference_an_outer_allocation() {
    for source in [
        include_str!("../../../quench-bench/lua/awfy/permute.lua"),
        include_str!("../../../quench-bench/lua/awfy/towers.lua"),
    ] {
        let solved = project(source);
        assert!(solved[0].is_some());
    }
}

#[test]
fn one_integer_cell_requires_a_reaching_store_and_a_unique_key() {
    let boolean = Type::language(ValueType::Boolean);
    for (writes, read, present) in [
        ("t[1]=false", "t[1]", true),
        ("t[-1]=true", "alias[-1]", true),
        ("t[1]=false t['1']=7", "t[1]", true),
        ("t[1]=false", "t[2]", false),
        ("t[1]=true alias[1]=nil", "t[1]", false),
        ("if arg[1] then t[1]=true end", "t[1]", false),
        ("t[4]=false t[3]=true", "t[4]", false),
    ] {
        let bodies = project(&format!("local t={{}} local alias=t {writes} return {read}"));
        let entry = bodies[0].as_ref().unwrap();
        assert_eq!(entry.returned.ty == boolean, present, "{writes} -> {read}");
    }
}

#[path = "projected_calls/forwarding.rs"]
mod forwarding;

#[test]
fn nested_record_reads_preserve_mutations_and_effects() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_storage.lua");
    for (change, replacement, retained) in [
        ("Vector.new(1)", "Vector.new(7)", false),
        ("t.n = n", "print(n) t.n = n", true),
        ("t.n = n", "error(n) t.n = n", true),
        ("total = total", "a.storage.n = 3 total = total", true),
        ("total = total", "print(a.storage == a) total = total", true),
    ] {
        let source = lua.replace(change, replacement);
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let direct = root.before.iter().flatten().any(|r| matches!(r.effect, Some(Effect::Direct(_))));
        assert_eq!(direct, retained, "{source}");
    }
}

#[test]
fn nil_initializer_requires_a_terminal_miss() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_empty.lua");
    for (prototype, retained) in [
        ("{first_idx = 79}", false),
        ("{storage = 7}", true),
        ("{storage = function() end}", true),
    ] {
        let source = lua.replace("{first_idx = 79}", prototype);
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let direct = effects(root).any(|e| matches!(e, Effect::Direct(_)));
        assert_eq!(direct, retained, "{source}");
    }
}

#[test]
fn bounded_loop_drops_only_unused_window_facts() {
    use quench_runtime::{bytecode::Op, staged::LoopWindow};
    for (bounds, bounded) in [("1,n", true), ("1.5,n,0.5", false)] {
        let source = format!("local n=arg[1] and 18000 or 0 local t=0 for i={bounds} do t=t+1 end print(t)");
        let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
        let (pc, prep) = program.function(0).instructions().enumerate()
            .find(|(_, ins)| ins.op() == Op::CountedLoopPrep).unwrap();
        let window = LoopWindow::from_base(prep.register_a());
        let bodies = project(&source);
        let row = bodies[0].as_ref().unwrap().before[pc + 1].as_ref().unwrap();
        assert_ne!(row.slots[window.counter().index()], Slot::UNSET);
        for reg in [window.remaining(), window.mode()] {
            assert_eq!(row.slots[reg.index()] == Slot::UNSET, bounded, "{source}");
        }
    }
}

#[test]
fn guarded_counted_sum_includes_skipped_steps() {
    for (seed, op, bounded) in [(3, "+", true), (3, "-", true), (2147483646, "+", false)] {
        let source = format!(
            "local total={seed}
             local n=arg[1] and 18000 or 0
             for i=1,n do if i>4 then total=total {op} 1 end end
             print(total)"
        );
        let bodies = project(&source);
        let output = effects(bodies[0].as_ref().unwrap()).any(|r| matches!(r, Effect::Line));
        assert_eq!(output, bounded, "{source}");
    }
}

#[test]
fn assignment_keeps_observable_builders_and_aliases() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_assign.lua");
    for (needle, replacement, retained, expected) in [
        ("alloc_array(10)", "alloc_array(20)", false, Some(20)),
        ("t.n = n", "print(n) t.n = n", true, None),
        ("t.n = n", "error(n) t.n = n", true, None),
        ("__index = Vector", "__index = Vector, __newindex = function(t,k,v) print(17) end", true, None),
        ("total = total", "local alias = v alias.storage = nil total = total", true, None),
        ("total = total", "local alias = v alias.storage = {n=11} total = total", true, None),
        ("total = total", "v = {storage = {n=5}} total = total", true, Some(5)),
        ("total = total", "print(v.storage == v) total = total", true, None),
        ("total = total", "v.storage.n = 7 total = total", true, None),
    ] {
        let source = lua.replace(needle, replacement);
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let direct = effects(root).any(|e| matches!(e, Effect::Direct(_)));
        assert_eq!(direct, retained, "{source}");
        let folded = |value| effects(root).any(|e| matches!(e, Effect::Constant(n) if n.as_int() == Some(value)));
        if let Some(value) = expected { assert!(folded(value), "{source}"); }
        if needle == "total = total" { assert!(!folded(10), "{source}"); }
    }
}

#[test]
fn guarded_assignment_respects_inherited_storage_and_control_flow() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_init.lua");
    for (needle, replacement, folded) in [
        ("first_idx = 1", "first_idx = 3", true),
        ("first_idx = 79", "first_idx = 79, storage = {n=7}", false),
        ("v.storage == nil", "i == 1", false),
        ("total = total", "v.storage.n = 7 total = total", false),
    ] {
        let source = lua.replace("(10)", "(20)").replace(needle, replacement);
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let capacity = effects(root).any(|r| matches!(r, Effect::Constant(n) if n.as_int() == Some(20)));
        assert_eq!(capacity, folded, "{source}");
    }
}

#[test]
fn repeated_receiver_calls_require_a_proven_idempotent_write() {
    let literal = include_str!("../../../quench-bench/primitives/cd/vector_lazy_init.lua");
    let local = literal.replace("if self.storage", "local size = 10\n    if self.storage").replace("n = 10", "n = size");
    for (lua, repeatable) in [
        (include_str!("../../../quench-bench/primitives/cd/vector_method.lua"), false),
        (literal, true), (local.as_str(), false),
    ] {
        for (needle, replacement, folded) in [
            ("first_idx = 1", "first_idx = 3", true),
            ("v:init()", "v:init() v:init()", repeatable),
            ("v:init()", "v:init() v.storage.n = 7 v:init()", false),
            ("v:init()", "v:init() print(v.storage)", false),
            ("v:init()", "v:init() v.storage.n = 7", false),
            ("first_idx = 79", "first_idx = 79, storage = {n=7}", false),
            ("if self.storage", "print(1) if self.storage", false),
            ("if self.storage", "error(3) if self.storage", false),
        ] {
            let source = lua.replace("10", "20").replace(needle, replacement);
            let bodies = project(&source);
            let root = bodies[0].as_ref().unwrap();
            assert_eq!(effects(root).any(|e| matches!(e, Effect::Direct(_))), !folded, "{source}");
            assert_eq!(effects(root).any(|e| matches!(e, Effect::Constant(n) if n.as_int() == Some(20))), folded, "{source}");
        }
    }
}

#[test]
fn scalar_replacement_requires_a_private_increment() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_increment.lua");
    check_private_increment(lua);
    let method = include_str!("../../../quench-bench/primitives/cd/vector_step.lua");
    check_private_increment(method);
    let last = include_str!("../../../quench-bench/primitives/cd/vector_last.lua");
    check_private_increment(last);
    let observed = last.replace("last_idx + 1", "last_idx + 5").replace("v.last_idx", "v.last_idx print(v.storage)");
    check_increment_source(observed, true);
    let changed = method.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.replace("v:step()", "v:step() v:step()"), true);
    check_increment_source(changed.replace("self.last_idx =", "print(1) self.last_idx ="), true);
}

#[test]
fn private_method_writes_select_the_last_definition_of_the_observed_field() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_sibling.lua");
    let changed = src.replace("last_idx = 2", "last_idx = 6");
    check_private_increment(&changed);
    check_increment_source(changed.replace("self.last_idx = 6", "self.last_idx = 4 self.last_idx = 6"), false);
    check_increment_source(changed.replace("self.last_idx = 6", "self.last_idx = 6 self.first_idx = 4"), false);
    check_increment_source(changed.replace("self.last_idx = 6", "print(1) self.last_idx = 6"), true);
    check_increment_source(changed.replace("v.last_idx", "(v.last_idx + v.storage.n)"), false);
    check_increment_source(src.replace("v.last_idx", "v.storage.n").replace("10", "6"), false);
}

#[test]
fn sibling_writes_preserve_only_untouched_receiver_fields() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_sibling_step.lua");
    check_private_increment(src);
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    let write = "self.last_idx = self.last_idx";
    check_increment_source(changed.replace(write, "self.first_idx = 3 self.last_idx = self.last_idx"), false);
    check_increment_source(changed.replace(write, "self.last_idx = 3 self.last_idx = self.last_idx"), true);
    check_increment_source(changed.replace(write, "print(1) self.last_idx = self.last_idx"), true);
}

#[test]
fn private_reads_commit_only_after_the_last_use_is_proven() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_pair.lua");
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace("v.last_idx + v.storage.n", "v.storage.n + v.last_idx"), false);
    check_increment_source(changed.replace("v:init()", "v:init() local alias = v alias.last_idx = 7"), true);
    check_increment_source(changed.replace("v:init()", "v:init() v.storage.n = 9;"), true);
    check_increment_source(changed.replace("v.storage.n", "v.storage.absent"), true);
}

#[test]
fn assigned_child_reads_require_a_reaching_private_definition() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_load.lua");
    let changed = src.replace("10}", "6}");
    let read = "self.last_idx = self.storage.n";
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace(read, &format!("self.first_idx = 4 {read}")), false);
    check_increment_source(src.replace(read, &format!("self.storage = {{n = 6}} {read}")), false);
    check_increment_source(changed.replace(read, &format!("print(1) {read}")), true);
    check_increment_source(changed.replace(read, &format!("self.storage.n = 3 {read}")), true);
    check_increment_source(changed.replace("storage.n", "storage.missing"), true);
}

#[test]
fn private_method_preserves_only_untouched_initial_fields() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_untouched.lua");
    let changed = src.replace("first_idx = 1", "first_idx = 6");
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace("v.first_idx", "v.missing"), true);
    check_increment_source(src.replace("self.last_idx = self.last_idx + 1", "self.first_idx = 6"), false);
}

#[test]
fn independent_callee_lookup_preserves_the_indexed_read() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_lookup_index.lua");
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[4]"), true);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn independent_callee_lookup_preserves_the_receiver_read() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_lookup.lua");
    let changed = src.replace("last_idx + 1", "last_idx + 5");
    check_increment_source(changed.clone(), false);
    check_increment_source(changed.replace("print(v.last_idx", "v.last_idx = 9 print(v.last_idx"), true);
}

#[test]
fn allocation_helper_preserves_only_private_increment() {
    for src in [
        include_str!("../../../quench-bench/primitives/cd/vector_alloc_step.lua"),
        include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.lua"),
    ] {
        check_private_increment(src);
        let noisy = src.replace("return t", "print(1) return t").replace("last_idx + 1", "last_idx + 5");
        check_increment_source(noisy, true);
    }
}

#[test]
fn indexed_write_requires_the_fresh_returned_child() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_alloc_write.lua");
    let read = src.replace("v.last_idx", "v.storage[1]");
    check_push(&read, true);
    check_push(&read.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&read.replace("] = 7", "] = 7; self.storage = alloc_array(10)"), false);
    let shared = read.replace("return t", "return shared");
    check_push(&format!("local shared = {{n = 10}}\n{shared}"), false);
}

fn check_private_increment(lua: &str) {
    for (prefix, retained) in [
        ("", false),
        ("local alias = v alias.last_idx = 7", true),
        ("print(v)", true),
    ] {
        let source = lua.replace("last_idx + 1", "last_idx + 5").replace("total = total", &format!("{prefix} total = total"));
        check_increment_source(source, retained);
    }
}

fn check_increment_source(source: String, retained: bool) {
    let bodies = project(&source);
    let root = bodies[0].as_ref().unwrap();
    let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
    let pc = program.function(0).instructions().position(|i| i.op() == quench_runtime::bytecode::Op::Call).unwrap();
    let call = root.before[pc].as_ref().unwrap().effect;
    assert_eq!(matches!(call, Some(Effect::Virtual)), !retained, "{source}");
    if retained {
        assert!(matches!(call, Some(Effect::Direct(_) | Effect::Callee(_))), "{source}");
    }
    let reads_six = program.function(0).instructions().zip(&root.before).any(|(ins, row)| {
        ins.op() == quench_runtime::bytecode::Op::GetField
            && matches!(row.as_ref().and_then(|r| r.effect), Some(Effect::Constant(n)) if n.as_int() == Some(6))
    });
    assert_eq!(reads_six, !retained, "{source}");
}

#[test]
fn indexed_store_requires_same_key_and_private_lifetime() {
    let lua = include_str!("../../../quench-bench/primitives/cd/vector_index.lua");
    let direct = [
        ("storage[1]", "storage[4]", true),
        ("storage[1] =", "storage[2] =", false),
        ("total = total", "local a=storage a[1]=9 total = total", false),
        ("total = total", "print(storage) total = total", false),
        ("storage[1] =", "setmetatable(storage,{__newindex=print}) storage[1] =", false),
    ];
    let slot = include_str!("../../../quench-bench/primitives/cd/vector_slot.lua");
    let nested = [
        ("storage[1]", "storage[4]", true),
        ("storage[1] =", "storage[2] =", false),
        ("total = total", "local a=v.storage a[1]=9 total = total", false),
        ("total = total", "v.storage={n=9} total = total", false),
        ("total = total + v.storage[1]", "total = total + v.storage[1] print(v.storage)", false),
    ];
    for (input, cases) in [(lua, direct), (slot, nested)] {
        for (from, to, folded) in cases {
            check_index(&input.replace(from, to), folded);
        }
    }
    check_index(&slot.replace("v.storage[1] = 7", "if i == 2 then v.storage[1] = 7 end"), false);
}

#[test]
fn sibling_index_requires_a_stable_key_and_receiver() {
    let key = include_str!("../../../quench-bench/primitives/cd/vector_key.lua");
    check_index(key, true);
    check_index(&key.replace("last_idx = 1", "last_idx = 4"), true);
    check_index(&key.replace("total = total", "v.last_idx=2 total = total"), false);
    check_index(&key.replace("total = total", "v.storage={n=9} total = total"), false);
    check_index(&key.replace("total = total", "local a=v.storage a[1]=9 total = total"), false);
}

#[test]
fn indexed_write_survives_only_an_independent_update() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_advance.lua");
    check_index(src, true);
    check_index(&src.replace("storage[1]", "storage[v.last_idx]"), false);
    check_index(&src.replace("storage[1]", "storage[2]"), false);
    check_index(&src.replace("total = total", "v.storage={n=9} total = total"), false);
    check_index(&src.replace("total = total", "print(v) total = total"), false);
    // Resolving a global callee between the write and its arguments preserves both cells.
    check_index(&src.replace("total = total + (v.last_idx + v.storage[1])", "print(v.last_idx + v.storage[1])"), true);
}

#[test]
fn method_updates_require_owned_storage_and_a_single_consumer() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_push.lua");
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[2]"), false);
    check_push(&src.replace("v:push()", "v:push() v:push()"), false);
    check_push(&src.replace("total = total", "print(v.storage) total = total"), false);
    check_push(&src.replace("self.storage[self.last_idx]", "print(1) self.storage[self.last_idx]"), false);
    let shared = src.replace("function Vector.new()", "local shared={n=10} function Vector.new()");
    check_push(&shared.replace("storage = {n = size}", "storage = shared"), false);
    let payload = include_str!("../../../quench-bench/primitives/cd/vector_payload.lua");
    check_push(payload, true);
    check_push(&payload.replace("push(x)", "push(unused, x)").replace("push(7)", "push(11, 7)"), true);
    check_push(&payload.replace("v:push(7)", "v:push(i)"), false);
    let stored = include_str!("../../../quench-bench/primitives/cd/vector_stored.lua");
    check_push(stored, true);
    check_push(&stored.replace("storage[1]", "storage[2]"), false);
    check_push(&stored.replace("v.storage[1]", "v.storage[1] print(v.last_idx)"), false);
    let guarded = include_str!("../../../quench-bench/primitives/cd/vector_guard.lua");
    check_push(guarded, true);
    check_push(&guarded.replace("self.storage == nil", "self.storage ~= nil"), false);
    check_push(&guarded.replace("self.storage[", "print(1) self.storage["), false);
    let bounded = include_str!("../../../quench-bench/primitives/cd/vector_bound.lua");
    check_push(bounded, true);
    check_push(&bounded.replace("size = 10", "size = 1"), true);
    check_push(&bounded.replace("size = 10", "size = 0"), false);
    check_push(&bounded.replace("storage.n", "storage.absent"), false);
}

#[test]
fn guarded_method_reads_require_a_silent_path() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_guards.lua");
    let bound = "if self.last_idx > self.storage.n then return end";
    check_push(src, true);
    check_push(&src.replace(bound, &format!("{bound} {bound}")), true);
    check_push(&src.replace("size = 10", "size = 0"), false);
    check_push(&src.replace(bound, &format!("print(1) {bound}")), false);
}

#[test]
fn assigned_element_requires_the_same_private_child_and_key() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_write.lua");
    let write = "self.storage[1] = 7";
    check_push(src, true);
    check_push(&src.replace("storage[1]", "storage[4]"), true);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&src.replace(write, &format!("print(1) {write}")), false);
    check_push(&src.replace(write, &format!("{write} self.storage = {{n = 10}}")), false);
    check_push(&src.replace("v:init()", "v:init() v.storage[1] = 9;"), false);
    let shared = src.replace("{n = 10}", "shared");
    check_push(&format!("local shared = {{n = 10}}\n{shared}"), false);
}

fn check_push(source: &str, folded: bool) {
    let rows = checked_index_rows(source, folded);
    assert_eq!(rows.iter().any(|(_, e)| matches!(e, Effect::Direct(_))), !folded, "{source}");
}

fn check_index(source: &str, folded: bool) {
    use quench_runtime::bytecode::Op;
    let rows = checked_index_rows(source, folded);
    assert_eq!(rows.iter().any(|e| matches!(e, (Op::SetIndex, Effect::Virtual))), folded, "{source}");
}

fn checked_index_rows(source: &str, folded: bool) -> Vec<(quench_runtime::bytecode::Op, quench_runtime::staged::abstract_frame::Effect)> {
    use quench_runtime::bytecode::Op;
    let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
    let bodies = project(source);
    let root = bodies[0].as_ref().unwrap();
    let rows: Vec<_> = program.function(0).instructions().zip(&root.before)
        .filter_map(|(i, row)| Some((i.op(), row.as_ref()?.effect?))).collect();
    assert_eq!(rows.iter().any(|e| matches!(e, (Op::GetIndex, Effect::Constant(n)) if n.as_int() == Some(7))), folded, "{source}");
    rows
}

#[test]
fn assigned_element_composes_with_receiver_increment() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_advance.lua");
    let pair = "(v.last_idx + v.storage[1])";
    check_push(src, true);
    check_push(&src.replace(pair, "v.storage[1]"), true);
    check_private_increment(&src.replace(pair, "v.last_idx"));
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(&src.replace("] = 7", "] = 7; self.storage = {n = 10}"), false);
}

#[test]
fn forward_jump_preserves_only_the_selected_arm() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_skip.lua");
    let skipped = include_str!("../../../quench-bench/primitives/cd/vector_child_dead_loop.lua");
    check_push(skipped, true);
    check_push(&skipped.replace("while j < 1 do j = j + 1 end",
        "while j < 1 do while j < 1 do j = j + 1 end end"), true);
    check_push(&skipped.replace("v.storage[1]", "v.storage[2]"), false);
    check_push(src, true);
    check_push(&src.replace("else return", "else print(1) return"), true);
    check_push(&src.replace("self.storage = {n = 10}", "print(1) self.storage = {n = 10}"), false);
    check_push(&src.replace("self.last_idx = self.last_idx + 1",
        "while self.last_idx < 3 do self.last_idx = self.last_idx + 1 end"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn scalar_helper_requires_a_silent_body() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_call.lua");
    check_push(src, true);
    check_push(&src.replace("return 7", "print(1) return 7"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn scalar_calls_compose_only_through_proven_targets() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_chain.lua");
    check_push(src, true);
    check_push(&src.replace("return base()", "local x = base() return x"), true);
    check_push(&src.replace("return base()", "local x = base() return base()"), true);
    check_push(&src.replace("return 7", "return base()"), false);
    let nested = src.replace("return 7", "return inner()");
    check_push(&format!("local function inner() return 7 end\n{nested}"), true);
    check_push(&src.replace("return 7", "print(1) return 7"), false);
    check_push(&src.replace("return base()", "print(1) return base()"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}

#[test]
fn folded_arithmetic_keeps_the_producer_proof() {
    let src = include_str!("../../../quench-bench/primitives/cd/vector_child_add.lua");
    check_push(src, true);
    check_push(&src.replace("return 5", "return 9").replace("base() + 2", "base() - 2"), true);
    check_push(&src.replace("return 5", "print(1) return 5"), false);
    check_push(&src.replace("return base()", "print(1) return base()"), false);
    check_push(&src.replace("return 5", "return setmetatable({}, {__add = function() print(1) return 7 end})"), false);
    check_push(&src.replace("base() + 2", "base() + base() - 3"), true);
    check_push(&src.replace("return 5", "return 2147483647"), false);
    check_push(&src.replace("v.storage[1]", "v.storage[2]"), false);
}
