//! Staged coverage tests: opcode names.

use super::*;

/// `Op::X` and `Class::X` count per file and name (`op:X`, `Class:X`), so a tier file that names an
/// opcode or a family is debt like a lane handler; a path into `Op` that is no opcode (`Op::COUNT`)
/// and a longer name ending in `Op::` (`WordOp::Add`) are not. The tree holds none today: these
/// tokens are absent from `derivation_debt.txt`, so a first one fails.
#[test]
fn opcode_and_family_names_count_per_file() {
    let words = vocabulary();
    let op = words.opcodes.iter().next().unwrap();
    let class = words.classes.iter().next().unwrap();
    let code = format!(
        "fn f() {{ a == Op::{op} || b == Op::{op} || c == Class::{class} || Op::COUNT == 0 || WordOp::{op} == d }}"
    );
    let mut debt = std::collections::BTreeMap::new();
    count_decisions(&code, "tier.rs", &words, &mut debt);
    assert_eq!(
        debt.get(&("tier.rs".to_owned(), format!("op:{op}"))),
        Some(&2)
    );
    assert_eq!(
        debt.get(&("tier.rs".to_owned(), format!("Class:{class}"))),
        Some(&1)
    );
    assert_eq!(debt.len(), 2, "{debt:?}");
}

/// Futamura's projections, enforced: every tier's meaning of an opcode is its staged row,
/// specialized. The debt of hand-written decisions only shrinks, and a new one fails here.
#[test]
fn tiers_derive_opcode_meaning_from_the_interpreter() {
    // `QUENCH_DEBT_WRITE=init` records the debt as it stands (the first baseline only).
    if std::env::var("QUENCH_DEBT_WRITE").as_deref() == Ok("init") {
        std::fs::write(
            src_root().join("staged/derivation_debt.txt"),
            render_debt(&derivation_debt()),
        )
        .unwrap();
        return;
    }
    let allowed = allowed_debt();
    let found = derivation_debt();
    let grew = debt_growth(&found, &allowed);
    assert!(
        grew.is_empty(),
        "new hand-written opcode meaning; derive it from the opcode's staged row instead:\n{}",
        grew.join("\n")
    );
    if found != allowed {
        if std::env::var_os("QUENCH_DEBT_WRITE").is_some() {
            std::fs::write(
                src_root().join("staged/derivation_debt.txt"),
                render_debt(&found),
            )
            .unwrap();
        } else {
            panic!(
                "derivation debt shrank ({} -> {}): rerun with QUENCH_DEBT_WRITE=1 to lower staged/derivation_debt.txt",
                allowed.values().sum::<usize>(),
                found.values().sum::<usize>()
            );
        }
    }
}

/// The baseline in `DEBT_FILE`, as the count each (file, token) pair is allowed.
fn allowed_debt() -> std::collections::BTreeMap<(String, String), usize> {
    DEBT_FILE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split(' ');
            let (file, token, count) = (
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
            );
            ((file.to_owned(), token.to_owned()), count.parse().unwrap())
        })
        .collect()
}

/// Each (file, token) pair whose found count exceeds its allowed count, as a report line.
fn debt_growth(
    found: &std::collections::BTreeMap<(String, String), usize>,
    allowed: &std::collections::BTreeMap<(String, String), usize>,
) -> Vec<String> {
    found
        .iter()
        .filter(|(key, count)| **count > allowed.get(*key).copied().unwrap_or(0))
        .map(|((file, token), count)| {
            format!(
                "{file} {token}: {count} (allowed {})",
                allowed
                    .get(&(file.clone(), token.clone()))
                    .copied()
                    .unwrap_or(0)
            )
        })
        .collect()
}

/// The encoders beside their decode arms (`Operation::encode_*`) write records the arm reads back as
/// the same variant with the fields it keeps. Asserted here, not by the encoders' debug assertions,
/// which this profile may compile out.
#[test]
fn staged_encoders_round_trip_through_their_decode_arms() {
    use quench_runtime::staged::Operation;
    type Row = Operation<u64, ()>;
    for (a, b, c, imm) in [(0u16, 1u16, 0u16, 0u32), (3, 7, 2, 5), (9, 4, 1, 40)] {
        assert_encoded_rows_decode_back(a, b, c, imm);
    }
    assert!(
        matches!(Row::of(Row::encode_nop()), Some(Operation::Nop)),
        "nop"
    );
    assert!(Row::is_call_index(Row::encode_call(0, 1, 0, 0).op() as u16));
    assert!(!Row::is_call_index(Row::encode_nop().op() as u16));
}

/// Each encoder's record decodes back to its arm's variant with the fields the arm keeps.
fn assert_encoded_rows_decode_back(a: u16, b: u16, c: u16, imm: u32) {
    use quench_runtime::staged::Operation;
    type Row = Operation<u64, ()>;
    let record = Row::encode_move(a, b);
    assert!(
        matches!(Row::of(record), Some(Operation::Move { destination, source }) if destination == a && source == b),
        "move {a} {b}"
    );
    let record = Row::encode_jump(imm);
    assert!(
        matches!(Row::of(record), Some(Operation::Jump)) && record.imm() == imm,
        "jump {imm}"
    );
    let record = Row::encode_get_field(a, b, c, imm);
    assert!(
        matches!(Row::of(record), Some(Operation::GetField { destination, .. }) if destination == a),
        "get_field {a} {b} {c} {imm}: {:?}",
        Row::of(record).is_some()
    );
    for record in [
        Row::encode_set_field(a, b, c, imm),
        Row::encode_set_this_field(a, b, c, imm),
    ] {
        assert!(
            matches!(Row::of(record), Some(Operation::SetField { value, atom, site, .. })
            if value == a && atom == record.atom_index() && site == record.cache_site_index()),
            "set_field {a} {b} {c} {imm}"
        );
    }
    let record = Row::encode_load_capture(a, b, c, imm);
    assert!(
        matches!(Row::of(record), Some(Operation::LoadCapture { destination, depth, slot, .. })
        if destination == a && depth == record.capture_depth() && slot == record.capture_slot()),
        "load_capture {a} {imm}"
    );
    assert_call_rows_decode_back(a, b, c, imm);
}

/// The call and construct encoders decode back to a call operation.
fn assert_call_rows_decode_back(a: u16, b: u16, c: u16, imm: u32) {
    use quench_runtime::staged::Operation;
    type Row = Operation<u64, ()>;
    assert!(
        matches!(
            Row::of(Row::encode_call(a, b, c, imm)),
            Some(Operation::Call(_))
        ),
        "call {a} {b} {c} {imm}"
    );
    assert!(
        matches!(
            Row::of(Row::encode_construct(a, b, c, imm)),
            Some(Operation::Call(_))
        ),
        "construct {a} {b} {c} {imm}"
    );
}

/// Each row constant a tier selects a row by (`staged::*_ROW`) names the opcode whose decode arm
/// its doc names: a record of that opcode decodes to that arm's variant. A constant naming another
/// opcode fails here, so a selector is a checked name of its row, not a second home of the opcode.
#[test]
fn row_selectors_decode_to_their_rows() {
    assert_plain_rows();
    assert_argument_and_literal_rows();
    assert_context_rows();
    assert_numeric_rows_hold_their_operator();
}

type Row = quench_runtime::staged::Operation<u64, ()>;

fn record_row(
    row: u16,
    a: u16,
    b: u16,
    c: u16,
    imm: u32,
) -> quench_runtime::bytecode::WideInstruction {
    quench_runtime::bytecode::WideInstruction::new(
        quench_runtime::bytecode::Op::from_index(row as usize).unwrap(),
        a,
        b,
        c,
        imm,
    )
}

fn decoded_row(row: u16, a: u16, b: u16, c: u16, imm: u32) -> Option<Row> {
    Row::of(record_row(row, a, b, c, imm))
}

/// The call, compare-jump, move and return rows decode from their operands alone.
fn assert_plain_rows() {
    use quench_runtime::staged::{self, Operation};
    assert!(
        matches!(
            decoded_row(staged::forms::PLAIN_CALL_ROW, 3, 4, 5, 0),
            Some(Operation::Call(_))
        ),
        "PLAIN_CALL_ROW"
    );
    assert!(
        matches!(
            decoded_row(staged::COMPARE_JUMP_ROW, 0, 1, 2, 0),
            Some(Operation::CompareJump { .. })
        ),
        "COMPARE_JUMP_ROW"
    );
    assert!(
        matches!(
            decoded_row(staged::MOVE_ROW, 1, 2, 0, 0),
            Some(Operation::Move {
                destination: 1,
                source: 2
            })
        ),
        "MOVE_ROW"
    );
    assert!(
        matches!(
            decoded_row(Row::RETURN_ROW, 1, 0, 0, 0),
            Some(Operation::Return { source: 1 })
        ),
        "RETURN_ROW"
    );
}

/// The argument read and the element definition decode from their operands, the latter as a
/// literal row under the tier's allocation proof.
fn assert_argument_and_literal_rows() {
    use quench_runtime::staged::Operation;
    assert!(
        (0..8).any(|slot| matches!(
            decoded_row(quench_runtime::staged::ARGUMENT_GET_ROW, 1, 2, 0, slot),
            Some(Operation::ArgumentGet {
                destination: 1,
                index: 2,
                ..
            })
        )),
        "ARGUMENT_GET_ROW"
    );
    // An element definition is a literal row: its decoder reads it under the tier's allocation proof.
    assert!(
        matches!(
            Row::decode_literal_with(
                record_row(Row::DEFINE_ELEMENT_OP as u16, 1, 2, 0, 3),
                None,
                ()
            ),
            Some(Operation::DefineElement {
                array: 2,
                index: 3,
                value: 1
            })
        ),
        "DEFINE_ELEMENT_OP"
    );
}

/// The method call and the constant load each decode against the table their operand names.
fn assert_context_rows() {
    use quench_runtime::staged::{self, Operation};
    // A method call names its site in the program's method-site table, so it decodes against one.
    let sites = [quench_runtime::bytecode::MethodSite::plain(8, 3, 0, 2)];
    let methods = staged::DecodeContext {
        constants: &[],
        constant_at: None,
        method_sites: &sites,
    };
    assert!(
        matches!(
            Row::decode(record_row(staged::METHOD_CALL_ROW, 3, 4, 5, 0), methods),
            Some(Operation::Call(_))
        ),
        "METHOD_CALL_ROW"
    );
    // A constant load reads its constant from the program's table, so it decodes against one.
    let constants = [staged::Constant::untyped(quench_runtime::Value::UNDEFINED)];
    let context = staged::DecodeContext {
        constants: &constants,
        constant_at: None,
        method_sites: &[],
    };
    assert!(
        matches!(
            Row::decode(record_row(staged::LOAD_CONST_ROW, 1, 0, 0, 0), context),
            Some(Operation::LoadConst { destination: 1, .. })
        ),
        "LOAD_CONST_ROW"
    );
}

/// Each numeric-arithmetic row decodes to a number operation for some operator immediate.
fn assert_numeric_rows_hold_their_operator() {
    use quench_runtime::staged::{self, Operation};
    for (row, name) in [
        (staged::BINARY_ROW, "BINARY_ROW"),
        (staged::NUMERIC_ADD_ROW, "NUMERIC_ADD_ROW"),
        (staged::NUMERIC_MULTIPLY_ROW, "NUMERIC_MULTIPLY_ROW"),
    ] {
        // The immediate names the operator, which a numeric-arithmetic row must hold as its own.
        assert!(
            (0..64).any(|operator| matches!(
                decoded_row(row, 1, 2, 3, operator),
                Some(Operation::Number(_))
            )),
            "{name}"
        );
    }
}
