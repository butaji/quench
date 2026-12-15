//! The operand forms of an operator row (`OPERANDS_*`) and the facts each form fixes. A form is described by a
//! small shape (the kind of each operand, the proof of its operation, and whether an int32 constant makes it an
//! int32 form); every fact is derived from that shape, so no fact is listed by hand.

/// `operator_row`'s operand forms: any operands (`binary_operation`); two registers; a register and a
/// constant on the right; a register and an int32 constant on the right; an int32 constant with any
/// other operand (`int32_binary_operation` for the two int32 forms); a constant on the left of a register.
pub(crate) const OPERANDS_ANY: u8 = 0;
pub(crate) const OPERANDS_REGISTERS: u8 = 1;
pub(crate) const OPERANDS_REGISTER_CONSTANT: u8 = 2;
pub(crate) const OPERANDS_REGISTER_INT32: u8 = 3;
pub(crate) const OPERANDS_INT32: u8 = 4;
/// Two registers the view's int32 kinds prove int32s (`int_kinds`): read with no tag test.
pub(crate) const OPERANDS_PROVEN: u8 = 5;
/// A register the view's int32 kinds prove an int32 and an int32 constant on the right.
pub(crate) const OPERANDS_PROVEN_INT32: u8 = 6;
/// Two registers the view did not prove: their int32 tags are tested once per execution, and a pair of
/// int32s runs the `OPERANDS_PROVEN` body in place; any other pair requickens the record to `OPERANDS_REGISTERS` for good.
pub(crate) const OPERANDS_GUARDED: u8 = 7;
/// A constant that is no int32 (`2.0 * x`, `1.5 - x`) on the left of a register: the mirror of
/// `OPERANDS_REGISTER_CONSTANT`, so a settled site notes nothing and keeps no general call-out.
pub(crate) const OPERANDS_CONSTANT_REGISTER: u8 = 8;
/// Marks a Number or any form whose site's feedback already holds every class the form can add
/// (`operand_feedback::form_noted`): the twin the noting form requickens to after its note, which runs
/// the same step and notes nothing, so a settled site pays no feedback per execution.
pub(crate) use quench_runtime::vm::engine_types::OPERANDS_NOTED;

/// The number of operand forms, one `FORM_SHAPES` entry each.
pub(crate) const FORM_COUNT: usize = 9;
/// The number of plain forms, which `PLAIN_PRECEDENCE` lists.
const PLAIN_FORM_COUNT: usize = 6;
/// The `widened` of a form whose refused step leaves the Number forms: the general step.
const WIDENS_TO_GENERAL: u8 = u8::MAX;
/// The `twin` of a form that notes nothing.
const NO_TWIN: u8 = u8::MAX;

/// The kind of one operand as a form's shape states it. `Any` is a wildcard in a shape, and the kind of an
/// operand that no form names (a local, an absent operand). `Int32Constant` is a constant that holds an int32:
/// on the right it is folded into the record's mode, on the left it is a plain int32 constant.
#[derive(Clone, Copy)]
pub(crate) enum FormOperand {
    Any,
    Register,
    Constant,
    Int32Constant,
}

/// How a form's operation is proved: nothing (`Plain`), the view's int32 kinds (`Proven`), or a guard that
/// tests each register's int32 tag once per execution (`Guarded`).
#[derive(Clone, Copy)]
enum Proof {
    Plain,
    Proven,
    Guarded,
}

/// The descriptor of an operand form. `int32_any` marks the form of an int32 constant with any other operand
/// (`OPERANDS_INT32`): the shape accepts an operand pair only when an int32 constant is among its operands.
#[derive(Clone, Copy)]
struct FormShape {
    left: FormOperand,
    right: FormOperand,
    proof: Proof,
    int32_any: bool,
}

/// The shape of each form, indexed by its `OPERANDS_*` value.
const FORM_SHAPES: [FormShape; FORM_COUNT] = [
    // OPERANDS_ANY
    FormShape { left: FormOperand::Any, right: FormOperand::Any, proof: Proof::Plain, int32_any: false },
    // OPERANDS_REGISTERS
    FormShape { left: FormOperand::Register, right: FormOperand::Register, proof: Proof::Plain, int32_any: false },
    // OPERANDS_REGISTER_CONSTANT
    FormShape { left: FormOperand::Register, right: FormOperand::Constant, proof: Proof::Plain, int32_any: false },
    // OPERANDS_REGISTER_INT32
    FormShape { left: FormOperand::Register, right: FormOperand::Int32Constant, proof: Proof::Plain, int32_any: false },
    // OPERANDS_INT32
    FormShape { left: FormOperand::Any, right: FormOperand::Any, proof: Proof::Plain, int32_any: true },
    // OPERANDS_PROVEN
    FormShape { left: FormOperand::Register, right: FormOperand::Register, proof: Proof::Proven, int32_any: false },
    // OPERANDS_PROVEN_INT32
    FormShape { left: FormOperand::Register, right: FormOperand::Int32Constant, proof: Proof::Proven, int32_any: false },
    // OPERANDS_GUARDED
    FormShape { left: FormOperand::Register, right: FormOperand::Register, proof: Proof::Guarded, int32_any: false },
    // OPERANDS_CONSTANT_REGISTER
    FormShape { left: FormOperand::Constant, right: FormOperand::Register, proof: Proof::Plain, int32_any: false },
];

/// The plain forms in the order an operand pair is matched against them: the first form whose shape accepts
/// the pair is its form. This is the arm order of the operand classification, with the wildcard form last.
const PLAIN_PRECEDENCE: [u8; PLAIN_FORM_COUNT] = [
    OPERANDS_REGISTERS,
    OPERANDS_REGISTER_INT32,
    OPERANDS_REGISTER_CONSTANT,
    OPERANDS_INT32,
    OPERANDS_CONSTANT_REGISTER,
    OPERANDS_ANY,
];

/// Whether two operand kinds are the same kind.
const fn is_kind(kind: FormOperand, wanted: FormOperand) -> bool {
    kind as u8 == wanted as u8
}

/// Whether a shape's operand kind `pattern` accepts the operand kind `kind`: `Any` accepts every kind.
const fn accepts_kind(pattern: FormOperand, kind: FormOperand) -> bool {
    is_kind(pattern, FormOperand::Any) || is_kind(pattern, kind)
}

/// Whether an int32 constant is one of the two operand kinds.
const fn has_int32(left: FormOperand, right: FormOperand) -> bool {
    is_kind(left, FormOperand::Int32Constant) || is_kind(right, FormOperand::Int32Constant)
}

/// Whether `shape` accepts an operand pair of kinds `left` and `right`.
const fn accepts(shape: FormShape, left: FormOperand, right: FormOperand) -> bool {
    accepts_kind(shape.left, left)
        && accepts_kind(shape.right, right)
        && (!shape.int32_any || has_int32(left, right))
}

/// The plain form of an operand pair of kinds `left` and `right` (`operand_form`): the first form of
/// `PLAIN_PRECEDENCE` whose shape accepts the pair.
pub(crate) const fn plain_form_of(left: FormOperand, right: FormOperand) -> u8 {
    let mut k = 0;
    while k < PLAIN_FORM_COUNT {
        let form = PLAIN_PRECEDENCE[k];
        if accepts(FORM_SHAPES[form as usize], left, right) {
            return form;
        }
        k += 1;
    }
    OPERANDS_ANY
}

/// Whether the shape's proof is `proof`.
const fn proof_is(shape: FormShape, proof: Proof) -> bool {
    shape.proof as u8 == proof as u8
}

/// Whether the shape involves an int32 constant: one among its operands, or the int32 form of any operand.
const fn involves_int32(shape: FormShape) -> bool {
    shape.int32_any || has_int32(shape.left, shape.right)
}

/// The kind an operand denotes once its int32 folding is dropped: an int32 constant is a constant.
const fn number_kind(kind: FormOperand) -> FormOperand {
    if is_kind(kind, FormOperand::Int32Constant) {
        FormOperand::Constant
    } else {
        kind
    }
}

/// The form a shape's refused step widens to (`widened`). A guarded pair widens to the general step, as its
/// guard leaves no Number form to fall back to. A plain pair without an int32 constant widens to the general
/// step (`ANY` itself widens past every form). Any other shape drops its proof and its int32 folding, which
/// leaves the Number form over the same operand kinds.
const fn widened_of(shape: FormShape) -> u8 {
    if proof_is(shape, Proof::Guarded) {
        OPERANDS_ANY
    } else if proof_is(shape, Proof::Plain) && !involves_int32(shape) {
        if is_kind(shape.left, FormOperand::Any) && is_kind(shape.right, FormOperand::Any) {
            WIDENS_TO_GENERAL
        } else {
            OPERANDS_ANY
        }
    } else {
        plain_form_of(number_kind(shape.left), number_kind(shape.right))
    }
}

/// The facts of base form `form`, derived from its shape. A form notes its operand pair when its shape is plain
/// and involves no int32 constant; such a form's twin is its noted form.
const fn derive(form: u8) -> FormFacts {
    let shape = FORM_SHAPES[form as usize];
    let notes = proof_is(shape, Proof::Plain) && !involves_int32(shape);
    let int32_right = is_kind(shape.right, FormOperand::Int32Constant);
    FormFacts {
        left_register: is_kind(shape.left, FormOperand::Register),
        left_constant: is_kind(shape.left, FormOperand::Constant),
        right_register: is_kind(shape.right, FormOperand::Register),
        right_constant: is_kind(shape.right, FormOperand::Constant) || int32_right,
        int32_constant: int32_right,
        int32_operation: int32_right || shape.int32_any,
        proof: shape.proof,
        notes,
        general: is_kind(shape.left, FormOperand::Any) && is_kind(shape.right, FormOperand::Any) && !involves_int32(shape),
        widened: widened_of(shape),
        twin: if notes { OPERANDS_NOTED | form } else { NO_TWIN },
    }
}

/// What an operand form fixes (`OPERANDS_*`): read by every operator row instance, never re-tested by hand.
#[derive(Clone, Copy)]
pub(crate) struct FormFacts {
    pub left_register: bool,   // b is a register
    pub left_constant: bool,   // b is a constant (CONSTANT_REGISTER)
    pub right_register: bool,  // c is a register
    pub right_constant: bool,  // c is a constant
    pub int32_constant: bool,  // c is an int32 constant held in the record's mode (REGISTER_INT32, PROVEN_INT32)
    pub int32_operation: bool, // uses numeric::int32_binary_operation (REGISTER_INT32, INT32, PROVEN_INT32)
    /// The one proof the form carries: `Proven` for PROVEN and PROVEN_INT32, `Guarded` for GUARDED.
    proof: Proof,
    pub notes: bool,           // records feedback (REGISTERS, REGISTER_CONSTANT, ANY, and not NOTED)
    pub general: bool,         // keeps the frame's general call-out (only ANY)
    pub widened: u8,           // the form its refused step widens to, or `WIDENS_TO_GENERAL`
    pub twin: u8,              // the OPERANDS_NOTED twin of a noting form, else `NO_TWIN`
}

impl FormFacts {
    /// Operands proven int32 (PROVEN, PROVEN_INT32).
    pub(crate) const fn proven(self) -> bool {
        matches!(self.proof, Proof::Proven)
    }

    /// Operands guarded by an int32 tag test per execution (GUARDED).
    pub(crate) const fn guarded(self) -> bool {
        matches!(self.proof, Proof::Guarded)
    }
}

/// The facts of operand form `form`, the base form's facts with a noted form's feedback dropped: a noted
/// form runs the same step as its base form and notes nothing.
const fn form_facts(form: u8) -> FormFacts {
    let base = derive(form & !OPERANDS_NOTED);
    if (form & OPERANDS_NOTED) == 0 {
        base
    } else {
        FormFacts { notes: false, twin: NO_TWIN, ..base }
    }
}

/// The residual facts of a row instance. A dynamic form cannot enter the row.
pub(crate) struct OperandForm<const FORM: u8>;

impl<const FORM: u8> OperandForm<FORM> {
    pub(crate) const FACTS: FormFacts = form_facts(FORM);
}

#[cfg(test)]
pub(crate) fn test_form_facts(form: u8) -> FormFacts {
    form_facts(form)
}

#[cfg(test)]
mod tests {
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
}
