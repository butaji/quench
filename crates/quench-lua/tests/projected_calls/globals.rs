//! Check the negative lookup proof against a freshly initialized bare realm.
use super::{LuaHost, NIL, compiler, project};
use quench_runtime::{Runtime, typed_ir::Type};

fn result(source: &str) -> Type {
    project(source)[0].as_ref().unwrap().returned.ty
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
