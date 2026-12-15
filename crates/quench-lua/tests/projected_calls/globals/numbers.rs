//! Numeric literals, operands and library rows: their folds, their integer limits, and what an observer keeps.
use super::super::{LuaHost, NIL, project};
use quench_runtime::typed_ir::{Lattice, Type};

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
        assert!(super::super::effects(root).any(|effect| matches!(effect, super::super::Effect::Alias(_))));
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
        assert!(!super::super::effects(root).any(|effect| matches!(effect, super::super::Effect::Alias(_))), "{source}");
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
        let line = super::super::effects(root).any(|effect| matches!(effect, super::super::Effect::Line));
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
    use super::super::{Count, Effect, effects};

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
    use super::super::{Count, Effect, effects};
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
