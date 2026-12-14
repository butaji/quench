//! The operand forms of an operator row (`OPERANDS_*`) and the facts each form fixes, as one table.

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

/// What an operand form fixes (`OPERANDS_*`): read by every operator row instance, never re-tested by hand.
#[derive(Clone, Copy)]
pub(crate) struct FormFacts {
    pub left_register: bool,   // b is a register
    pub left_constant: bool,   // b is a constant (CONSTANT_REGISTER)
    pub right_register: bool,  // c is a register
    pub right_constant: bool,  // c is a constant
    pub int32_constant: bool,  // c is an int32 constant held in the record's mode (REGISTER_INT32, PROVEN_INT32)
    pub int32_operation: bool, // uses numeric::int32_binary_operation (REGISTER_INT32, INT32, PROVEN_INT32)
    pub proven: bool,          // operands proven int32 (PROVEN, PROVEN_INT32)
    pub guarded: bool,         // GUARDED
    pub notes: bool,           // records feedback (REGISTERS, REGISTER_CONSTANT, ANY, and not NOTED)
    pub general: bool,         // keeps the frame's general call-out (only ANY)
    pub widened: u8,           // the form its refused step widens to, or `WIDENS_TO_GENERAL`
    pub twin: u8,              // the OPERANDS_NOTED twin of a noting form, else `NO_TWIN`
}

/// The `widened` of a form whose refused step leaves the Number forms: the general step.
const WIDENS_TO_GENERAL: u8 = u8::MAX;
/// The `twin` of a form that notes nothing.
const NO_TWIN: u8 = u8::MAX;

/// The nine base forms, indexed by their `OPERANDS_*` value.
const BASE_FORMS: [FormFacts; 9] = [
    // OPERANDS_ANY
    FormFacts {
        left_register: false, left_constant: false, right_register: false, right_constant: false, int32_constant: false,
        int32_operation: false, proven: false, guarded: false, notes: true, general: true,
        widened: WIDENS_TO_GENERAL, twin: OPERANDS_NOTED | OPERANDS_ANY,
    },
    // OPERANDS_REGISTERS
    FormFacts {
        left_register: true, left_constant: false, right_register: true, right_constant: false, int32_constant: false,
        int32_operation: false, proven: false, guarded: false, notes: true, general: false,
        widened: OPERANDS_ANY, twin: OPERANDS_NOTED | OPERANDS_REGISTERS,
    },
    // OPERANDS_REGISTER_CONSTANT
    FormFacts {
        left_register: true, left_constant: false, right_register: false, right_constant: true, int32_constant: false,
        int32_operation: false, proven: false, guarded: false, notes: true, general: false,
        widened: OPERANDS_ANY, twin: OPERANDS_NOTED | OPERANDS_REGISTER_CONSTANT,
    },
    // OPERANDS_REGISTER_INT32
    FormFacts {
        left_register: true, left_constant: false, right_register: false, right_constant: true, int32_constant: true,
        int32_operation: true, proven: false, guarded: false, notes: false, general: false,
        widened: OPERANDS_REGISTER_CONSTANT, twin: NO_TWIN,
    },
    // OPERANDS_INT32
    FormFacts {
        left_register: false, left_constant: false, right_register: false, right_constant: false, int32_constant: false,
        int32_operation: true, proven: false, guarded: false, notes: false, general: false,
        widened: OPERANDS_ANY, twin: NO_TWIN,
    },
    // OPERANDS_PROVEN
    FormFacts {
        left_register: true, left_constant: false, right_register: true, right_constant: false, int32_constant: false,
        int32_operation: false, proven: true, guarded: false, notes: false, general: false,
        widened: OPERANDS_REGISTERS, twin: NO_TWIN,
    },
    // OPERANDS_PROVEN_INT32
    FormFacts {
        left_register: true, left_constant: false, right_register: false, right_constant: true, int32_constant: true,
        int32_operation: true, proven: true, guarded: false, notes: false, general: false,
        widened: OPERANDS_REGISTER_CONSTANT, twin: NO_TWIN,
    },
    // OPERANDS_GUARDED
    FormFacts {
        left_register: true, left_constant: false, right_register: true, right_constant: false, int32_constant: false,
        int32_operation: false, proven: false, guarded: true, notes: false, general: false,
        widened: OPERANDS_ANY, twin: NO_TWIN,
    },
    // OPERANDS_CONSTANT_REGISTER
    FormFacts {
        left_register: false, left_constant: true, right_register: true, right_constant: false, int32_constant: false,
        int32_operation: false, proven: false, guarded: false, notes: true, general: false,
        widened: OPERANDS_ANY, twin: OPERANDS_NOTED | OPERANDS_CONSTANT_REGISTER,
    },
];

/// The facts of operand form `form`, the base form's row with a noted form's feedback dropped: a noted
/// form runs the same step as its base form and notes nothing.
pub(crate) const fn form_facts(form: u8) -> FormFacts {
    let base = BASE_FORMS[(form & !OPERANDS_NOTED) as usize];
    if (form & OPERANDS_NOTED) == 0 {
        base
    } else {
        FormFacts { notes: false, twin: NO_TWIN, ..base }
    }
}
