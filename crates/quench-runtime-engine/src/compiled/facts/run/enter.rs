use super::*;

/// Enters the model's frame at `pc` and steps the point's relations over `instruction`.
pub(super) fn enter_model(
    model: &Model<'_>,
    point: &mut Point,
    text: &Text<'_>,
    pc: usize,
    instruction: WideInstruction,
) {
    model.enter_frame(pc, point);
    let lookup = ranges::lookup(&point.types, text.constants);
    point
        .relations
        .step(model, pc, instruction, text.written, &lookup);
}
