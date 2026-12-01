//! Staged coverage tests: selector aliases.

use super::*;

use quench_runtime::bytecode::Op;
use quench_runtime::staged::{self, Operation};

type Row = Operation<u64, ()>;
type Is = fn(&Row) -> bool;

#[test]
fn crate_alias_selectors_name_one_row() {
    let (names, failures) = quench_runtime::staged::alias_pins::crate_alias_failures();
    let pinned: Vec<&str> = names
        .into_iter()
        .filter(|name| !name.starts_with("wasm_array_new"))
        .collect();
    assert_eq!(
        pinned, CRATE_ALIAS_SELECTORS,
        "staged::alias_pins pins CRATE_ALIAS_SELECTORS, in order"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The aliases from `reads_named_field` through `writes_element`: each with the opcode test
/// it names and the operation row it must decode to.
fn alias_table_reads_and_writes() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    let mut table = vec![
        ("reads_named_field", staged::reads_named_field, |o| {
            matches!(o, Operation::GetField { .. })
        }),
        ("reads_element", staged::reads_element, |o| {
            matches!(
                o,
                Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }
            )
        }),
        ("writes_element", staged::writes_element, |o| {
            matches!(
                o,
                Operation::ElementWrite { .. } | Operation::IndexWrite { .. }
            )
        }),
    ];
    table.extend(alias_table_computes_and_loads());
    table
}

/// The aliases from `computes_binary` through `increments`, in the order `ALIAS_SELECTORS` pins.
fn alias_table_computes_and_loads() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    let mut table = vec![
        ("computes_binary", staged::computes_binary, |o| {
            matches!(
                o,
                Operation::Binary { .. } | Operation::Number(_) | Operation::Equality { .. }
            )
        }),
        ("computes_unary", staged::computes_unary, |o| {
            matches!(
                o,
                Operation::Unary { .. }
                    | Operation::Number(_)
                    | Operation::LogicalNot { .. }
                    | Operation::TypeofTest { .. }
                    | Operation::TypeofIndex { .. }
                    | Operation::TypeofString { .. }
                    | Operation::Void { .. }
            )
        }),
        ("loads_constant", staged::loads_constant, |o| {
            matches!(o, Operation::LoadConst { .. })
        }),
        ("converts_numeric", staged::converts_numeric, |o| {
            matches!(o, Operation::Number(_))
        }),
        ("increments", staged::increments, |o| {
            matches!(o, Operation::Number(_) | Operation::IncDecLocal { .. })
        }),
    ];
    table.extend(alias_table_calls_and_returns());
    table
}

/// The aliases from `calls` through `requires_object_coercible`, in the order `ALIAS_SELECTORS` pins.
fn alias_table_calls_and_returns() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    vec![
        ("calls", staged::calls, |o| matches!(o, Operation::Call(_))),
        ("calls_array", staged::calls_array, |o| {
            matches!(o, Operation::SpreadCall { .. })
        }),
        ("jumps", staged::jumps, |o| matches!(o, Operation::Jump)),
        ("returns", staged::returns, |o| {
            matches!(o, Operation::Return { .. })
        }),
        ("reads_capture", staged::reads_capture, |o| {
            matches!(o, Operation::LoadCapture { .. })
        }),
        ("reads_name", staged::reads_name, |o| {
            matches!(o, Operation::LoadName { .. })
        }),
        (
            "reads_environment_slot",
            staged::reads_environment_slot,
            |o| matches!(o, Operation::LoadEnvLocal { .. }),
        ),
        (
            "defines_array_element",
            staged::defines_array_element,
            |o| matches!(o, Operation::DefineElement { .. }),
        ),
        (
            "requires_object_coercible",
            staged::requires_object_coercible,
            |o| matches!(o, Operation::RequireObjectCoercible { .. }),
        ),
    ]
}

/// The aliases from `writes_this_field` through `writes_capture`, in the order `ALIAS_SELECTORS` pins.
fn alias_table_control_and_calls() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    let mut table = vec![
        ("writes_this_field", staged::writes_this_field, |o| {
            matches!(o, Operation::SetField { .. })
        }),
        ("makes_closure", staged::makes_closure, |o| {
            matches!(o, Operation::Allocate { .. })
        }),
        ("clones_environment", staged::clones_environment, |o| {
            matches!(o, Operation::CloneEnv { .. })
        }),
        (
            "stores_environment_slot",
            staged::stores_environment_slot,
            |o| matches!(o, Operation::StoreEnvLocal { .. }),
        ),
        (
            "writes_environment_slot",
            staged::writes_environment_slot,
            |o| matches!(o, Operation::StoreEnvLocal { .. }),
        ),
        ("writes_capture", staged::writes_capture, |o| {
            matches!(o, Operation::StoreCapture { .. })
        }),
    ];
    table.extend(alias_table_jumps_and_calls());
    table
}

/// The aliases from `jumps_when_false` through `loads_this`, in the order `ALIAS_SELECTORS` pins.
fn alias_table_jumps_and_calls() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    let mut table = vec![
        ("jumps_when_false", staged::jumps_when_false, |o| {
            matches!(o, Operation::JumpIf { taken: false, .. })
        }),
        ("does_nothing", staged::does_nothing, |o| {
            matches!(o, Operation::Nop)
        }),
        ("stores_var_binding", staged::stores_var_binding, |o| {
            matches!(o, Operation::Protocol { .. })
        }),
        ("loads_this", staged::loads_this, |o| {
            matches!(o, Operation::LoadThis { .. })
        }),
    ];
    table.extend(alias_table_suspensions_and_calls());
    table
}

/// The aliases from `awaits` through `calls_method_site`, in the order `ALIAS_SELECTORS` pins.
fn alias_table_suspensions_and_calls() -> Vec<(&'static str, fn(Op) -> bool, Is)> {
    vec![
        ("awaits", staged::awaits, |o| {
            matches!(o, Operation::Suspend { .. })
        }),
        ("constructs", staged::constructs, |o| {
            matches!(o, Operation::Call(_) | Operation::SuperCall { .. })
        }),
        ("selects_string_case", staged::selects_string_case, |o| {
            matches!(o, Operation::StringCaseIndex { .. })
        }),
        (
            "requires_iterator_result",
            staged::requires_iterator_result,
            |o| matches!(o, Operation::RequireIteratorResult { .. }),
        ),
        ("compare_jump", staged::compare_jump, |o| {
            matches!(o, Operation::CompareJump { .. })
        }),
        ("binary", staged::binary, |o| {
            matches!(
                o,
                Operation::Binary { .. } | Operation::Number(_) | Operation::Equality { .. }
            )
        }),
        ("copies_register", staged::copies_register, |o| {
            matches!(o, Operation::Move { .. })
        }),
        ("calls_method_site", staged::calls_method_site, |o| {
            matches!(o, Operation::Call(_))
        }),
    ]
}

/// Whether some record of `op`, over a range of immediates and operand shapes, decodes to a row
/// that `is` accepts, under one of the decode contexts the tiers use.
fn decodes_documented_row(op: Op, is: Is) -> bool {
    use quench_runtime::bytecode::{MethodSite, WideInstruction};
    use quench_runtime::staged::{Constant, DecodeContext};
    let constants = [Constant::untyped(quench_runtime::Value::UNDEFINED); 4];
    let sites = [MethodSite::plain(8, 3, 0, 2); 4];
    let contexts = [
        DecodeContext::EMPTY,
        DecodeContext {
            constants: &constants,
            constant_at: None,
            method_sites: &sites,
        },
    ];
    (0..48u32).any(|imm| {
        [(1u16, 2u16, 3u16), (0, 1, 0), (1, 0, 0)]
            .iter()
            .any(|&(a, b, c)| {
                let record = WideInstruction::new(op, a, b, c, imm);
                contexts
                    .iter()
                    .any(|&context| Row::decode(record, context).is_some_and(|o| is(&o)))
                    || Row::decode_literal_with(record, None, ()).is_some_and(|o| is(&o))
                    || Row::decode_lane(record).is_some_and(|o| is(&o))
                    || Row::decode_load_name(record, ()).is_some_and(|o| is(&o))
            })
    })
}

#[test]
fn alias_selectors_name_one_row() {
    let mut aliases = alias_table_reads_and_writes();
    aliases.extend(alias_table_control_and_calls());
    assert_eq!(
        aliases.iter().map(|(name, ..)| *name).collect::<Vec<_>>(),
        ALIAS_SELECTORS,
        "the test's aliases are ALIAS_SELECTORS, in order"
    );
    let mut failures = Vec::new();
    for (name, alias, is) in &aliases {
        let ops: Vec<Op> = (0..Op::COUNT)
            .map(|index| Op::from_index(index).unwrap())
            .filter(|&op| alias(op))
            .collect();
        match ops.as_slice() {
            [op] if decodes_documented_row(*op, *is) => {}
            [op] => failures.push(format!(
                "{name}: {} does not decode to the documented operation",
                Op::NAMES[*op as usize]
            )),
            _ => failures.push(format!("{name}: true for {} opcodes, not one", ops.len())),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
