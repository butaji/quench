use super::*;

/// One form's facts as the hand-written table stated them, in `FormFacts` field order: left_register,
/// left_constant, right_register, right_constant, int32_constant, int32_operation, proven, guarded, notes,
/// general, widened, twin.
type Row = (bool, bool, bool, bool, bool, bool, bool, bool, bool, bool, u8, u8);

/// The old `BASE_FORMS` table, indexed by `OPERANDS_*`.
const OLD_ROWS: [Row; FORM_COUNT] = [
    // OPERANDS_ANY
    (false, false, false, false, false, false, false, false, true, true, WIDENS_TO_GENERAL, OPERANDS_NOTED | OPERANDS_ANY),
    // OPERANDS_REGISTERS
    (true, false, true, false, false, false, false, false, true, false, OPERANDS_ANY, OPERANDS_NOTED | OPERANDS_REGISTERS),
    // OPERANDS_REGISTER_CONSTANT
    (true, false, false, true, false, false, false, false, true, false, OPERANDS_ANY, OPERANDS_NOTED | OPERANDS_REGISTER_CONSTANT),
    // OPERANDS_REGISTER_INT32
    (true, false, false, true, true, true, false, false, false, false, OPERANDS_REGISTER_CONSTANT, NO_TWIN),
    // OPERANDS_INT32
    (false, false, false, false, false, true, false, false, false, false, OPERANDS_ANY, NO_TWIN),
    // OPERANDS_PROVEN
    (true, false, true, false, false, false, true, false, false, false, OPERANDS_REGISTERS, NO_TWIN),
    // OPERANDS_PROVEN_INT32
    (true, false, false, true, true, true, true, false, false, false, OPERANDS_REGISTER_CONSTANT, NO_TWIN),
    // OPERANDS_GUARDED
    (true, false, true, false, false, false, false, true, false, false, OPERANDS_ANY, NO_TWIN),
    // OPERANDS_CONSTANT_REGISTER
    (false, true, true, false, false, false, false, false, true, false, OPERANDS_ANY, OPERANDS_NOTED | OPERANDS_CONSTANT_REGISTER),
];

/// The row of a facts value, in the order of `Row`.
fn row_of(facts: FormFacts) -> Row {
    (
        facts.left_register,
        facts.left_constant,
        facts.right_register,
        facts.right_constant,
        facts.int32_constant,
        facts.int32_operation,
        facts.proven(),
        facts.guarded(),
        facts.notes,
        facts.general,
        facts.widened,
        facts.twin,
    )
}

#[test]
fn derived_facts_match_the_old_table() {
    for (form, expected) in OLD_ROWS.iter().enumerate() {
        assert_eq!(row_of(derive(form as u8)), *expected, "form {form}");
    }
}

#[test]
fn noted_forms_drop_their_feedback() {
    for form in [OPERANDS_ANY, OPERANDS_REGISTERS, OPERANDS_REGISTER_CONSTANT, OPERANDS_CONSTANT_REGISTER] {
        let noted = form_facts(form | OPERANDS_NOTED);
        let base = derive(form);
        assert!(!noted.notes, "form {form}");
        assert_eq!(noted.twin, NO_TWIN, "form {form}");
        assert_eq!(noted.widened, base.widened, "form {form}");
        assert_eq!(noted.general, base.general, "form {form}");
    }
}
