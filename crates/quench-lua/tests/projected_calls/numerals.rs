use super::*;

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
            effects(body)
                .any(|row| matches!(row, Effect::Constant(n) if n.to_bits() == expected.to_bits())),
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
        (
            "local n = tonumber(arg[1]) if n then return 1 else return n end",
            false,
        ),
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

#[test]
fn only_private_unit_windows_can_count_trips() {
    for (consumer, expected) in [
        ("for i=1,n do print('tick') end", 2),
        ("for i=1,n do print(i) end", 0),
        ("for i=1,n do print(n) end", 0),
        ("for i=2,n do print('tick') end", 0),
        ("for i=1,n,2 do print('tick') end", 0),
        ("for i=1,n do print('tick') end return n", 0),
    ] {
        let bodies = project(&format!("local n=tonumber(arg[1]) or 1; {consumer}"));
        let entry = bodies[0].as_ref().unwrap();
        let trips = effects(entry).filter(|row| matches!(row, Effect::Trips(_)));
        assert_eq!(trips.count(), expected, "{consumer}");
        assert_eq!(
            effects(entry).any(|row| matches!(row, Effect::NumberOr { .. })),
            expected == 0
        );
    }
}

#[test]
fn a_borrowed_spelling_cannot_escape_the_activation() {
    for (after, accepted) in [
        ("print('n=' .. n)", true),
        ("print(n .. '!')", true),
        ("print(n .. n)", true),
        ("print('n=' .. n) return n", false),
        ("return n + 1", false),
        ("return function() return n end", false),
    ] {
        let bodies = project(&format!(
            "local n=tonumber(arg[1]) or 1; for i=1,n do print('tick') end {after}"
        ));
        let entry = bodies[0].as_ref().unwrap();
        assert_eq!(
            effects(entry).any(|row| matches!(row, Effect::Trips(_))),
            accepted,
            "{after}"
        );
        if accepted {
            assert!(effects(entry).any(|row| matches!(row, Effect::Concatenate(_))));
        }
    }
}

#[test]
fn recursive_guards_bound_integral_steps_only_while_they_cannot_skip() {
    for (start, stop, step, expected) in [
        (1, 17, "+1", Some((1, 17))),
        (20, 3, "-1", Some((3, 20))),
        (1, 16, "+2", None),
        (1, 17, "+0.5", None),
    ] {
        let source = format!(
            "local function f(c) if c=={stop} then return c end
             return f(c{step}) end return f({start})"
        );
        let bodies = project(&source);
        let entry = bodies[1].as_ref().unwrap().before[0].as_ref().unwrap();
        let slot = entry.slots[0];
        let range = slot.ty.int_range().or_else(|| slot.value.reals().int32());
        assert_eq!(range.map(|r| (r.min, r.max)), expected, "{source}");
    }
}

#[test]
fn exact_unary_preserves_the_numeric_subtype() {
    use quench_runtime::staged::host_rows::ExactUnary::{Abs, Floor, Ceil};
    use quench_runtime::staged::host_rows::ParsedNumber::{Float, Int};
    for n in [i64::MIN, -1, 0, 1, i64::MAX] {
        assert!(matches!(Abs.apply(Int(n)), Int(value) if value == n.wrapping_abs()));
    }
    for f in [-0.0_f64, -1.0, -2.5, f64::NEG_INFINITY] {
        assert!(matches!(Abs.apply(Float(f)), Float(value) if value.to_bits() == f.abs().to_bits()));
    }
    assert!(matches!(Floor.apply(Float(-2.1)), Int(-3)));
    assert!(matches!(Ceil.apply(Float(-2.1)), Int(-2)));
    for op in [Floor, Ceil] {
        assert!(matches!(op.apply(Int(i64::MAX)), Int(i64::MAX)));
        assert!(matches!(op.apply(Float(i64::MAX as f64)), Float(_)));
        assert!(matches!(op.apply(Float(-0.0)), Int(0)));
    }
    let bodies = project("local abs=math.abs return abs(-17)");
    let root = bodies[0].as_ref().unwrap();
    assert!(effects(root).any(|effect| matches!(effect, Effect::Constant(n) if n.as_int() == Some(17))));
}

#[test]
fn square_root_uses_float_results_even_for_perfect_squares() {
    use quench_runtime::staged::host_rows::{ExactUnary::Sqrt, ParsedNumber::{Float, Int}};
    for i in [0, 4, 17, i64::MAX] {
        assert!(matches!(Sqrt.apply(Int(i)), Float(v) if v == (i as f64).sqrt()));
    }
    assert!(matches!(Sqrt.apply(Float(-0.0)), Float(v) if v.is_sign_negative() && v == 0.0));
    assert!(matches!(Sqrt.apply(Int(-1)), Float(v) if v.is_nan()));
    let bodies = project("local sqrt=math.sqrt return sqrt(4)");
    let root = bodies[0].as_ref().unwrap();
    assert!(effects(root).any(|e| matches!(e, Effect::Constant(v)
        if v.as_int().is_none() && v.as_number() == Some(2.0))));
}

#[test]
fn trigonometric_rows_keep_float_results_and_signed_zero() {
    use quench_runtime::staged::host_rows::{ExactUnary, ParsedNumber::{Float, Int}};
    for (name, op, apply) in [
        ("sin", ExactUnary::Sin, f64::sin as fn(f64) -> f64),
        ("cos", ExactUnary::Cos, f64::cos),
    ] {
        for n in [Int(i64::MAX), Float(-0.0), Float(0.1), Float(-3.75)] {
            let expected = apply(n.float());
            assert!(matches!(op.apply(n), Float(x) if x.to_bits() == expected.to_bits()));
        }
        let bodies = project(&format!("local f=math.{name} return f(1)"));
        assert!(effects(bodies[0].as_ref().unwrap()).any(|e| matches!(e,
            Effect::Constant(v) if v.as_int().is_none() && v.as_number() == Some(apply(1.0))
        )));
    }
}

#[test]
fn logical_choices_keep_only_the_selected_operands() {
    use quench_runtime::typed_ir::IntRange;
    for (expr, minimum) in [
        ("(x == y) and 0 or ((x < y) and -1 or 1)", -1),
        ("(not x and 0) or 1", 0),
        ("((x or y) and 0) or 1", 0),
    ] {
        let bodies = project(&format!("local x,y = arg[1],arg[2] return {expr}"));
        let expected = Slot::of_ints(IntRange::bounds(minimum, 1).unwrap());
        assert_eq!(bodies[0].as_ref().unwrap().returned.ty, expected.ty, "{expr}");
    }
}
