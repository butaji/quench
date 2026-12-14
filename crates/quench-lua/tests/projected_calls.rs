//! The primary word alone cannot distinguish zero results from one nil.
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::staged::abstract_flow::{Count, Solved};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Effect, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::{self, DecodeContext, abstract_program};

fn project(source: &str) -> Vec<Option<Solved>> {
    let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
    let constants = |i| staged::Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let mut stage = Abstract::bare_host(&LuaHost::new("returns.lua", Vec::new()), "_G");
    let mut entry = AbstractFrame::new(usize::from(program.function(0).registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    abstract_program::project(&mut stage, &program, context, (0, entry))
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
        assert_eq!(bodies[1].as_ref().unwrap().count, count);
        assert_eq!(applied(&bodies), [expected]);
    }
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
    assert!(effects(fail).any(|row| matches!(row, Effect::Abrupt)));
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
        assert_eq!(
            key.returned.ty,
            quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::String)
        );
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
    use quench_runtime::typed_ir::Type;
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
    use quench_runtime::{ValueType, typed_ir::Type};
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
    use quench_runtime::{ValueType, typed_ir::Type};
    let bodies = project("local t = {} t[1] = 7 t['1'] = 'text' return t['1']");
    let entry = bodies[0].as_ref().unwrap();
    assert_eq!(entry.returned.ty, Type::language(ValueType::String));
    for key in ["length", "map", "toString"] {
        let bodies = project(&format!("local t = {{}} return t.{key}"));
        assert_eq!(
            bodies[0].as_ref().unwrap().returned.ty,
            Type::language(ValueType::Undefined)
        );
    }
    let bodies = project("local t = {} t[1] = 7 return t[arg[1]]");
    assert_eq!(
        bodies[0].as_ref().unwrap().returned.ty,
        Type::NUMBER.join(Type::language(ValueType::Undefined))
    );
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
        assert_eq!(
            bodies[0].as_ref().unwrap().returned.ty,
            quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Undefined)
        );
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
    assert_eq!(after.slots[changed[0]], before.slots[usize::from(source)]);
    assert_eq!(after.slots[changed[0]], body.returned);
}

#[test]
fn projected_numerals_preserve_lua_grammar_and_binary64_rounding() {
    use quench_runtime::Value;
    let tiny = Value::from_float_bits64(1);
    let above_one = Value::from_float_bits64(1.0f64.to_bits() + 1);
    for (text, expected) in [
        ("NaN", Value::UNDEFINED),
        ("inf", Value::UNDEFINED),
        ("0x+1", Value::UNDEFINED),
        ("-.e1", Value::UNDEFINED),
        ("  -0x10000000000000001 ", Value::integer(-1)),
        ("0x1p-1074", tiny),
        ("0x1.00000000000000001p-1075", tiny),
        ("0x1.000000000000080000001p0", above_one),
    ] {
        let bodies = project(&format!("local n = tonumber('{text}') return n"));
        let body = bodies[0].as_ref().unwrap();
        assert!(
            effects(body).any(|row| matches!(row, Effect::Constant(n) if n.to_bits() == expected.to_bits())),
            "{text}"
        );
    }
}

#[test]
fn only_a_presence_test_can_erase_a_dynamic_number() {
    for (source, expected) in [
        ("if tonumber(arg[1]) then print('yes') end", true),
        ("if tonumber(arg[1]) then return 1 else return 0 end", true),
        ("return tonumber(arg[1])", false),
        ("return tonumber(arg[1]) or 1", false),
        ("local n = tonumber(arg[1]) if n then return n end", false),
        ("local n = tonumber(arg[1]) if n then return 1 else return n end", false),
        ("if tonumber(arg[1], 16) then return 1 end", false),
    ] {
        let bodies = project(source);
        let entry = bodies[0].as_ref().unwrap();
        let recognized = effects(entry).any(|row| matches!(row, Effect::Recognize { .. }));
        assert_eq!(recognized, expected, "{source}");
    }
}

#[test]
fn number_choices_preserve_zero_fraction_and_absence() {
    use quench_runtime::staged::closed_numbers::NumberHeld;
    for (left, right, expected) in [
        ("1", "0", Some(NumberHeld::Int32)),
        ("0", "bad", Some(NumberHeld::Optional)),
        ("-0.0", "0", Some(NumberHeld::Float64)),
        ("1", "2.25", Some(NumberHeld::Float64)),
        ("-0.0", "bad", None),
        ("1.25", "bad", None),
        ("9007199254740993", "bad", None),
    ] {
        let bodies = project(&format!(
            "local t = arg[1] and '{left}' or '{right}' return tonumber(t)"
        ));
        let entry = bodies[0].as_ref().unwrap();
        let held = effects(entry).find_map(|effect| match effect {
            Effect::Choice(choice) => Some(choice.held),
            _ => None,
        });
        assert_eq!(held, expected, "{left} / {right}");
        if let Some(held) = held {
            assert_eq!(entry.returned.number_held(), Some(held));
        }
    }
}

#[path = "projected_calls/globals.rs"]
mod globals;

#[test]
fn implicit_returns_keep_the_reserved_nil_word_at_both_entries() {
    use quench_runtime::{ValueType, typed_ir::Type};

    let bodies = project("local function emit(value) print(value) end emit('kept')");
    for body in &bodies[..2] {
        let solved = body.as_ref().unwrap();
        assert_eq!(solved.count, Count::Zero);
        assert_eq!(solved.returned.ty, Type::language(ValueType::Undefined));
    }
}
