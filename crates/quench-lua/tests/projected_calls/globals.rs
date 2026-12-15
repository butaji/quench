//! Check the negative lookup proof against a freshly initialized bare realm.
use super::{LuaHost, NIL, compiler, project};
use quench_runtime::{Runtime, typed_ir::{Lattice, Type}};

fn result(source: &str) -> Type {
    project(source)[0].as_ref().unwrap().returned.ty
}

#[test]
fn an_entry_shares_its_program_until_the_realm_is_replaced() {
    use std::rc::Rc;

    let mut realm = Runtime::new_bare(LuaHost::new("entry.lua", Vec::new()));
    let first = Rc::new(compiler::compile_chunk(b"x = 42", "entry.lua").unwrap());
    realm.execute_bare(Rc::clone(&first)).unwrap();
    assert!(Rc::strong_count(&first) > 1);

    let next = compiler::compile_chunk(b"assert(x == nil)", "next.lua").unwrap();
    realm.execute_bare(&next).unwrap();
    assert_eq!(Rc::strong_count(&first), 1);
    realm.execute_bare(next).unwrap();
}

#[test]
fn installed_bindings_never_fold_to_missing() {
    let mut realm = Runtime::new_bare(LuaHost::new("globals.lua", Vec::new()));
    let empty = compiler::compile_chunk(b"", "globals.lua").unwrap();
    realm.execute_bare(&empty).unwrap();
    let names = realm.global_names();
    assert!(names.iter().any(|name| name == "math"));
    for name in names {
        let read = format!("return _G[{name:?}]");
        assert_ne!(result(&read), NIL, "{name}");
    }
}

#[test]
fn a_missing_binding_is_nil_only_before_a_possible_write() {
    assert_eq!(result("return missing"), NIL);
    assert_eq!(result("local t = _G; return t.missing"), NIL);
    for write in [
        "missing = 7",
        "local t = _G; t.missing = 7",
        "_G[arg[1]] = 7",
        "if arg[1] then missing = 7 end",
    ] {
        assert_ne!(result(&format!("{write}; return missing")), NIL, "{write}");
    }
}

#[test]
fn missing_parent_fields_preserve_optional_own_values() {
    let prefix = "local p = {}
        local t = setmetatable({ next = nil }, { __index = p })
        if arg[1] then t.next = t end";
    let optional = Type::language(quench_runtime::ValueType::Object).join(NIL);
    assert_eq!(result(&format!("{prefix} return t.next")), optional);
    assert_eq!(result(&format!("{prefix} return t.other")), NIL);
    for write in ["p.next = 7", "p[arg[2]] = 7", "if arg[2] then p.next = 7 end"] {
        assert_ne!(result(&format!("{prefix} {write} return t.next")), optional, "{write}");
    }
}

#[test]
fn parent_writes_revisit_an_earlier_lookup_in_a_callee() {
    let source = "local p = {}
        local t = setmetatable({}, { __index = p })
        local function read() return t.n end
        local before = read()
        p.n = 7
        return read()";
    assert_ne!(result(source), NIL);
}

#[test]
fn only_proven_nil_fields_leave_a_table_empty() {
    use super::{Effect, effects};
    for (fields, empty) in [
        ("n = nil", true),
        ("x = nil, y = nil", true),
        ("x = nil, y = nil, z = nil", true),
        ("x = false, y = nil", false),
        ("x = nil, y = 0, z = nil", false),
        ("x = arg[1]", false),
    ] {
        let bodies = project(&format!("local t = {{ {fields} }} return t"));
        let entry = bodies[0].as_ref().unwrap();
        let folded = effects(entry).any(|effect| matches!(effect, Effect::EmptyRecord(_)));
        assert_eq!(folded, empty, "{fields}");
    }
}

#[test]
fn receiver_fields_survive_a_second_call_to_the_same_factory() {
    let source = "local function make(key)
        local t = {}
        t.name = key
        return t
    end
    local first = make('a')
    local second = make('b')
    return first.name";
    assert_eq!(result(source), Type::language(quench_runtime::ValueType::String));
}

#[test]
fn ordered_integer_arguments_preserve_the_selected_operand() {
    for (expression, expected) in [
        ("math.max(42,10)", 42),
        ("math.min(-8,-9)", -9),
        ("math.min(7,4,6,2,5)", 2),
        ("math.max(-4,0,0,-1)", 0),
        ("math.max(3)", 3),
    ] {
        let bodies = project(&format!("return ({expression})"));
        let root = bodies[0].as_ref().unwrap();
        let range = root.returned.ty.int_range().unwrap();
        assert_eq!((range.min, range.max), (expected, expected), "{expression}");
        assert!(super::effects(root).any(|effect| matches!(effect, super::Effect::Alias(_))));
    }
}

#[test]
fn library_rows_require_an_intact_method_and_a_decided_comparison() {
    for source in [
        "return (math.max())",
        "return (math.min({},{}))",
        "return (math.max(arg[1], 1))",
        "return (math.max('a','b'))",
        "local m=math m.max=function() return 1 end return (math.max(2,3))",
        "math[arg[1]]=nil return (math.min(2,3))",
        "math={} return (math.max(2,3))",
    ] {
        let bodies = project(source);
        let root = bodies[0].as_ref().unwrap();
        assert!(!super::effects(root).any(|effect| matches!(effect, super::Effect::Alias(_))), "{source}");
    }
}

#[test]
fn an_integer_line_preserves_the_hosts_output_contract() {
    for (arguments, direct) in [
        ("42", true),
        ("-1", true),
        ("0", true),
        ("42.0", false),
        ("-0.0", false),
        ("1.5", false),
        ("1, 2", false),
        ("true", false),
        ("nil", false),
        ("{}", false),
    ] {
        let bodies = project(&format!("print({arguments})"));
        let root = bodies[0].as_ref().unwrap();
        let line = super::effects(root).any(|effect| matches!(effect, super::Effect::Line));
        assert_eq!(line, direct, "{arguments}");
    }
}

#[test]
fn numeral_payloads_preserve_integer_limits_and_float_signs() {
    use quench_runtime::Host;
    use quench_runtime::staged::host_rows::{HostRow, ParsedNumber};
    let host = LuaHost::new("numbers.lua", vec![]);
    let id = quench_lua::stdlib::TONUMBER_ID;
    let Some(HostRow::ParseNumber(parser)) = host.function_row(id.0 as usize) else {
        panic!("missing conversion row");
    };
    for (text, value) in [
        ("  +9223372036854775807 ", i64::MAX),
        ("-9223372036854775808", i64::MIN),
        ("-0", 0),
        ("0xffffffffffffffff", -1),
        ("-0X10000000000000001", -1),
        ("-0x8000000000000000", i64::MIN),
    ] {
        assert!(matches!(parser.parse(text), Some(ParsedNumber::Int(n)) if n == value), "{text}");
    }
    for (text, value) in [
        ("9223372036854775808", i64::MAX as f64),
        ("-9223372036854775809", i64::MIN as f64),
        ("-0.0", -0.0),
        ("-0x0p0", -0.0),
        ("0x1.ep+1", 3.75),
    ] {
        let Some(ParsedNumber::Float(n)) = parser.parse(text) else { panic!("{text}") };
        assert_eq!(n.to_bits(), value.to_bits(), "{text}");
    }
    for text in ["-", "0x", "1.0e", "1 2", "7\0", "１２"] {
        assert!(parser.parse(text).is_none(), "{text}");
    }
}

#[test]
fn observing_a_dynamic_number_preserves_its_single_normal_result() {
    use super::{Count, Effect, effects};

    let bodies = project("return tonumber(arg[1])");
    let entry = bodies[0].as_ref().unwrap();
    assert_eq!(entry.count, Count::One);
    assert!(entry.exits.abrupt.is_none());
    assert_eq!(entry.returned.ty, Type::NUMBER.join(NIL));
    let grammar = effects(entry).find_map(|row| match row {
        Effect::ParseNumber { grammar, .. } => Some(grammar),
        _ => None,
    }).unwrap();
    assert_eq!(grammar.scan_integer(b"0", None).unwrap().1, Some(0));
    assert_eq!(grammar.scan_integer(b"1.5", None).unwrap().1, None);
    assert!(grammar.scan_integer(b"missing", None).is_none());
}

#[test]
fn numeric_default_is_consumed_only_by_the_absent_edge() {
    use super::{Count, Effect, effects};
    use quench_runtime::staged::{Concrete, value_encoding::ValueLayout};

    for default in [0, 1, 27] {
        let bodies = project(&format!("return tonumber(arg[1]) or {default}"));
        let entry = bodies[0].as_ref().unwrap();
        let row = effects(entry).find_map(|effect| match effect {
            Effect::NumberOr { row, .. } => Some(row),
            _ => None,
        }).expect("the two number arms meet at the same destination");
        assert_eq!(entry.count, Count::One);
        assert_eq!(entry.returned.ty, Type::NUMBER);
        assert!(effects(entry).any(|effect| matches!(effect, Effect::Branch(true))));
        let mut stage = Concrete::new();
        for (input, expected) in [
            ("bad", default), ("0", 0), ("", default), ("-2", -2),
            ("0xffffffffffffffff", -1), ("1.25", i64::MIN),
        ] {
            let length = ValueLayout::string_length_word(input.len() as u64, false);
            let mut text = length.to_ne_bytes().to_vec();
            text.extend_from_slice(input.as_bytes());
            let word = row.fold(&mut stage, text.as_ptr() as u64,
                |_, _| i64::MIN as u64, |_, n| n);
            assert_eq!(word as i64, expected, "{input:?} or {default}");
        }
    }
}

#[test]
fn an_observable_missing_arm_keeps_the_optional_value() {
    use super::{Effect, effects};

    for source in [
        "return tonumber(arg[1]) or f()",
        "return tonumber(arg[1]) or 1.5",
        "return tonumber(arg[1]) and 1",
        "local n = tonumber(arg[1]) return n or 1, n",
    ] {
        let bodies = project(source);
        let entry = bodies[0].as_ref().unwrap();
        assert!(!effects(entry).any(|effect| matches!(effect, Effect::NumberOr { .. })), "{source}");
    }
}

#[test]
fn only_unobserved_literal_cells_can_disappear() {
    use super::{Effect, effects};
    for (read, empty) in [
        ("print(t.other)", true),
        ("print(t.tag)", false),
        ("print(t[arg[1]])", false),
        ("return t", false),
    ] {
        let bodies = project(&format!("local t={{tag='value'}} {read}"));
        let entry = bodies[0].as_ref().unwrap();
        let folded = effects(entry).any(|effect| matches!(effect, Effect::EmptyRecord(_)));
        assert_eq!(folded, empty, "{read}");
    }
}

#[test]
fn environment_homes_follow_lexical_identity_and_activation() {
    use super::{Effect, effects};
    let source = "
        local function make()
            local value=7
            return function() return value end
        end
        local function other()
            local value=9
            return function() return value end
        end
        local a=make()
        local b=other()
        print(a()+b())";
    for (input, repeated) in [(source.to_owned(), false), (source.replace("b=other()", "b=make()"), true)] {
        let bodies = project(&input);
        let home = |index: usize| {
            effects(bodies[index].as_ref().unwrap()).find_map(|effect| match effect {
                Effect::Environment { slot, .. } => Some(slot),
                _ => None,
            })
        };
        assert_eq!(home(1), home(2));
        assert_eq!(home(1).is_none(), repeated);
        if !repeated {
            assert_eq!(home(3), home(4));
            assert!(home(3).is_some());
            assert_ne!(home(1), home(3));
            assert_ne!(home(0), home(1));
        }
    }
}

#[test]
fn dropping_an_unread_capture_preserves_its_initializer_effect() {
    use super::{Effect, effects};
    for (call, observed) in [("", false), ("read()", true)] {
        let input = format!(
            "local function owner()
                local n=print('observed')
                local function read() return n end
                {call}
            end
            owner()"
        );
        let bodies = project(&input);
        let owner = bodies[1].as_ref().unwrap();
        assert!(effects(owner).any(|row| matches!(row, Effect::Line)));
        assert_eq!(
            effects(owner).any(|row| matches!(row, Effect::Environment { write: true, .. })),
            observed
        );
    }
}

#[test]
fn a_nil_declaration_and_a_later_nil_reset_have_different_reaching_values() {
    use super::{Effect, effects};
    for (assignment, direct) in [
        ("f=function() return 7 end", true),
        ("f=function() return 7 end f=nil", false),
        ("f=function() return 7 end if arg[1] then f=nil end", false),
        ("f=function() return 7 end for i=1,2 do f=nil end", false),
        ("if arg[1] then f=function() return 7 end end", false),
    ] {
        let source = format!(
            "local function make()
                local t={{}}
                setmetatable(t, {{}})
                local f
                {assignment}
                return function() return f() end
            end
            local call=make()
            print(call())"
        );
        let bodies = project(&source);
        let caller = bodies[3].as_ref().unwrap();
        assert_eq!(
            effects(caller).any(|row| matches!(row, Effect::Direct(2))),
            direct,
            "{assignment}"
        );
    }
}

#[test]
fn publication_through_a_cached_table_preserves_only_definite_methods() {
    use super::{Effect, effects};
    let install = "function T:m() return 7 end";
    for (method, direct) in [
        (install.to_owned(), true),
        (format!("if arg[1] then {install} end"), false),
        (format!("{install} T.m=nil"), false),
    ] {
        let source = format!(
            "local loaded
            local function make()
              local T={{tag='type'}}
              function T.new() return setmetatable({{}}, {{__index=T}}) end
              {method}
              return {{class=T}}
            end
            local function get()
              if not loaded then loaded=make() end
              return loaded
            end
            local T=get().class
            local v=T.new()
            return v:m()"
        );
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert_eq!(matches!(effects(root).last(), Some(Effect::Direct(3))), direct);
    }
}

const PROTECTED: &str = "local function fail(name)
    error('absent '..name)
end
local function test()
    local ok, detail=pcall(fail, 'module')
    local function read() return detail end
    if ok then print(read()) end
end
test()
";

#[test]
fn only_an_unobserved_quiet_failure_can_reduce_to_its_status() {
    use super::{Effect, effects};
    for (source, discard) in [
        (PROTECTED.to_owned(), true),
        (PROTECTED.replace("if ok", "if not ok"), false),
        (PROTECTED.replace("error(", "print('notice') error("), false),
        (PROTECTED.replace("error(", "_G.saved=name error("), false),
    ] {
        let bodies = project(&source);
        let owner = bodies[2].as_ref().unwrap();
        let constant = effects(owner).any(|row| matches!(row,
            Effect::Constant(v) if v == quench_runtime::Value::FALSE));
        assert_eq!(constant, discard, "{source}");
        if discard {
            assert!(owner.exits.abrupt.is_none());
            assert!(bodies[0].as_ref().unwrap().exits.abrupt.is_none());
        }
    }
}

#[test]
fn retiring_one_read_cannot_retire_another_in_the_same_body() {
    use super::{Effect, effects};
    for observer in ["", "print(t.tag)", "print(t[arg[1]])"] {
        let input = format!(
            "local function owner()
                local t={{tag='value'}}
                local x=t.tag
                local function read() return x end
                {observer}
            end
            owner()"
        );
        let bodies = project(&input);
        let owner = bodies[1].as_ref().unwrap();
        assert_eq!(
            effects(owner).any(|row| matches!(row, Effect::EmptyRecord(_))),
            observer.is_empty()
        );
    }
}

#[test]
fn a_later_store_is_invisible_only_to_a_single_earlier_read() {
    use super::{Effect, effects};
    for (earlier, repeat, absent) in [
        ("", "", true),
        ("t.x=f", "", false),
        ("t[arg[1]]=f", "", false),
        ("", "load('x')", false),
    ] {
        let source = format!(
            "local t={{}}
             local function f() return 1 end
             local function load(k)
                 local v=t[k]
                 if v==nil then v=f t[k]=v end
                 return v
             end
             {earlier}
             load('x')
             {repeat}"
        );
        let bodies = project(&source);
        let loader = bodies.iter().flatten().find(|b| b.source == 2).unwrap();
        let missing = effects(loader).any(|e| matches!(e, Effect::Constant(v) if v.is_undefined()));
        assert_eq!(missing, absent, "{source}");
    }
}

#[test]
fn distinct_dispatch_keys_preserve_their_own_initializer_edges() {
    use super::{Effect, effects};
    for (guard, definite) in [("true", true), ("arg[1]", false)] {
        let source = format!(
            "local modules={{}}
             local function load(name) return modules[name]() end
             modules.other=function() return {{}} end
             modules.main=function()
               local T={{tag='type'}}
               if {guard} then function T.new() return 7 end end
               local S={{}}
               local other=load('other')
               function S:run() return T.new() end
               return S
             end
             local s=load('main')
             print(s:run())"
        );
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let folded = effects(root).any(|e| matches!(e, Effect::Constant(n) if n.as_int() == Some(7)));
        assert_eq!(folded, definite, "{guard}");
    }
}
