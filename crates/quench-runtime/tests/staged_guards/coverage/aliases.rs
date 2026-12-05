//! The single-opcode aliases of the staged layer and of its crate-private operations. Each alias is
//! true for exactly one opcode, whose record decodes to the operation the alias names.

use super::*;
use quench_runtime::bytecode::{MethodSite, Op, WideInstruction};
use quench_runtime::staged::{self, Constant, DecodeContext};

/// The staged single-opcode aliases (`staged::jumps`, `staged::calls`, ...) that `alias_selectors_name_one_row`
/// pins: each is true for exactly one opcode, whose record decodes to the operation its doc names. The debt
/// scan counts an alias's opcode as derived only when this list names the alias.
pub(super) const ALIAS_SELECTORS: &[&str] = &[
    "reads_named_field",
    "reads_element",
    "writes_element",
    "computes_binary",
    "computes_unary",
    "loads_constant",
    "converts_numeric",
    "increments",
    "calls",
    "calls_array",
    "jumps",
    "returns",
    "reads_capture",
    "reads_name",
    "reads_environment_slot",
    "defines_array_element",
    "requires_object_coercible",
    "writes_this_field",
    "makes_closure",
    "clones_environment",
    "stores_environment_slot",
    "writes_environment_slot",
    "writes_capture",
    "jumps_when_false",
    "does_nothing",
    "stores_var_binding",
    "loads_this",
    "awaits",
    "constructs",
    "selects_string_case",
    "requires_iterator_result",
    "compare_jump",
    "binary",
    "copies_register",
    "calls_method_site",
];

/// The single-opcode aliases over crate-private operations (the Wasm families), which the crate's
/// `staged::alias_pins` pins as `alias_selectors_name_one_row` pins the public ones.
pub(super) const CRATE_ALIAS_SELECTORS: &[&str] = &[
    "wasm_branch_table",
    "wasm_simd",
    "wasm_simd_shuffle",
    "wasm_memory_address",
    "wasm_memory_load",
    "wasm_memory_store",
    "wasm_f64_unary",
    "wasm_instance_binding",
    "wasm_fill_registers",
];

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

/// The predicate an alias's decoded operation satisfies.
type Is = fn(&Row) -> bool;

/// An alias: its name, its opcode selector, and the predicate on the operation a record of that
/// opcode decodes to.
type Alias = (&'static str, fn(Op) -> bool, Is);

/// One alias of the table: its name, its selector, and the operation pattern a decode must match.
macro_rules! alias {
    ($name:literal, $selector:expr, $($pattern:pat_param)|+) => {
        ($name, $selector, |o| matches!(o, $($pattern)|+))
    };
}

/// Every alias of the table, in the order `ALIAS_SELECTORS` pins.
fn alias_table() -> Vec<Alias> {
    let mut all = element_and_arithmetic_aliases();
    all.extend(environment_and_capture_aliases());
    all.extend(control_and_protocol_aliases());
    all
}

fn element_and_arithmetic_aliases() -> Vec<Alias> {
    vec![
        alias!("reads_named_field", staged::reads_named_field, Operation::GetField { .. }),
        alias!("reads_element", staged::reads_element, Operation::ElementRead { .. } | Operation::ElementReadOperand { .. }),
        alias!("writes_element", staged::writes_element, Operation::ElementWrite { .. } | Operation::IndexWrite { .. }),
        alias!("computes_binary", staged::computes_binary, Operation::Binary { .. } | Operation::Number(_) | Operation::Equality { .. }),
        alias!("computes_unary", staged::computes_unary, Operation::Unary { .. } | Operation::Number(_) | Operation::LogicalNot { .. } | Operation::TypeofTest { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } | Operation::Void { .. }),
        alias!("loads_constant", staged::loads_constant, Operation::LoadConst { .. }),
        alias!("converts_numeric", staged::converts_numeric, Operation::Number(_)),
        alias!("increments", staged::increments, Operation::Number(_) | Operation::IncDecLocal { .. }),
        alias!("calls", staged::calls, Operation::Call(_)),
        alias!("calls_array", staged::calls_array, Operation::SpreadCall { .. }),
        alias!("jumps", staged::jumps, Operation::Jump),
        alias!("returns", staged::returns, Operation::Return { .. }),
    ]
}

fn environment_and_capture_aliases() -> Vec<Alias> {
    vec![
        alias!("reads_capture", staged::reads_capture, Operation::LoadCapture { .. }),
        alias!("reads_name", staged::reads_name, Operation::LoadName { .. }),
        alias!("reads_environment_slot", staged::reads_environment_slot, Operation::LoadEnvLocal { .. }),
        alias!("defines_array_element", staged::defines_array_element, Operation::DefineElement { .. }),
        alias!("requires_object_coercible", staged::requires_object_coercible, Operation::RequireObjectCoercible { .. }),
        alias!("writes_this_field", staged::writes_this_field, Operation::SetField { .. }),
        alias!("makes_closure", staged::makes_closure, Operation::Allocate { .. }),
        alias!("clones_environment", staged::clones_environment, Operation::CloneEnv { .. }),
        alias!("stores_environment_slot", staged::stores_environment_slot, Operation::StoreEnvLocal { .. }),
        alias!("writes_environment_slot", staged::writes_environment_slot, Operation::StoreEnvLocal { .. }),
        alias!("writes_capture", staged::writes_capture, Operation::StoreCapture { .. }),
        alias!("jumps_when_false", staged::jumps_when_false, Operation::JumpIf { taken: false, .. }),
    ]
}

fn control_and_protocol_aliases() -> Vec<Alias> {
    vec![
        alias!("does_nothing", staged::does_nothing, Operation::Nop),
        alias!("stores_var_binding", staged::stores_var_binding, Operation::Protocol { .. }),
        alias!("loads_this", staged::loads_this, Operation::LoadThis { .. }),
        alias!("awaits", staged::awaits, Operation::Suspend { .. }),
        alias!("constructs", staged::constructs, Operation::Call(_) | Operation::SuperCall { .. }),
        alias!("selects_string_case", staged::selects_string_case, Operation::StringCaseIndex { .. }),
        alias!("requires_iterator_result", staged::requires_iterator_result, Operation::RequireIteratorResult { .. }),
        alias!("compare_jump", staged::compare_jump, Operation::CompareJump { .. }),
        alias!("binary", staged::binary, Operation::Binary { .. } | Operation::Number(_) | Operation::Equality { .. }),
        alias!("copies_register", staged::copies_register, Operation::Move { .. }),
        alias!("calls_method_site", staged::calls_method_site, Operation::Call(_)),
    ]
}

#[test]
fn alias_selectors_name_one_row() {
    let aliases = alias_table();
    assert_eq!(
        aliases.iter().map(|(name, ..)| *name).collect::<Vec<_>>(),
        ALIAS_SELECTORS,
        "the test's aliases are ALIAS_SELECTORS, in order"
    );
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
    let failures = alias_failures(&aliases, &contexts);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The failures of the aliases: each one whose selector is not true for exactly one opcode, or
/// whose opcode does not decode to the operation it names.
fn alias_failures(aliases: &[Alias], contexts: &[DecodeContext<'_>]) -> Vec<String> {
    aliases
        .iter()
        .filter_map(|(name, alias, is)| alias_failure(name, *alias, *is, contexts))
        .collect()
}

/// The failure of one alias, if it has one.
fn alias_failure(
    name: &str,
    alias: fn(Op) -> bool,
    is: Is,
    contexts: &[DecodeContext<'_>],
) -> Option<String> {
    let ops: Vec<Op> = (0..Op::COUNT)
        .map(|index| Op::from_index(index).unwrap())
        .filter(|&op| alias(op))
        .collect();
    match ops.as_slice() {
        [op] if decodes_to(*op, is, contexts) => None,
        [op] => Some(format!(
            "{name}: {} does not decode to the documented operation",
            Op::NAMES[*op as usize]
        )),
        _ => Some(format!("{name}: true for {} opcodes, not one", ops.len())),
    }
}

/// Whether some record of `op`, under one of `contexts` or a literal, lane or named-load decoder,
/// decodes to an operation that `is` accepts.
fn decodes_to(op: Op, is: Is, contexts: &[DecodeContext<'_>]) -> bool {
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
