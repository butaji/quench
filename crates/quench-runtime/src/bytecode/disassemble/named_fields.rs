use super::*;

/// The signed constant and boolean fields, which print under the field's own name.
pub(super) fn write_named_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
    layout: FieldLayout,
) -> fmt::Result {
    match layout {
        FieldLayout::SignedConstant => {
            write!(
                output,
                " {}={}",
                field_name(field),
                instruction.field_value(field) as i16
            )
        }
        FieldLayout::BooleanFlag => {
            write!(
                output,
                " {}={:?}",
                field_name(field),
                instruction.boolean_field(field)
            )
        }
        _ => Ok(()),
    }
}
