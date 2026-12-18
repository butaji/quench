use iced_x86::{
    BlockEncoder, BlockEncoderOptions, BlockEncoderResult, Instruction, InstructionBlock,
};

use super::{COLD_BASE, HOT_BASE, NO_NEW_OFFSET, Part, BITNESS};
use super::ops::Op;

fn encode(
    ops: &[Op],
    [hot, cold]: &[Part; 2],
    buffer: &mut Vec<Instruction>,
) -> Option<Vec<BlockEncoderResult>> {
    let instruction = |k: usize| ops[k].instr;
    buffer.extend(hot.clone().map(instruction));
    let split = buffer.len();
    buffer.extend(cold.clone().map(instruction));
    let (hot, cold) = buffer.split_at(split);
    let blocks = [
        InstructionBlock::new(hot, HOT_BASE),
        InstructionBlock::new(cold, COLD_BASE),
    ];
    BlockEncoder::encode_slice(
        BITNESS,
        &blocks[..if cold.is_empty() { 1 } else { blocks.len() }],
        BlockEncoderOptions::RETURN_NEW_INSTRUCTION_OFFSETS,
    )
    .ok()
}

/// Encode each part and record where its operations landed.
pub(super) fn encode_parts(
    ops: &[Op],
    parts: &[Part; 2],
    instructions: &mut Vec<Instruction>,
    address: &mut Vec<usize>,
) -> Option<(Vec<u8>, usize)> {
    let blocks = encode(ops, parts, instructions)?;
    let hot_len = blocks.first()?.code_buffer.len();
    address.resize(ops.len(), 0);
    let mut code = Vec::new();
    for (indexes, block) in parts.iter().zip(blocks) {
        for (k, offset) in indexes.clone().zip(block.new_instruction_offsets) {
            let offset = (offset != NO_NEW_OFFSET).then_some(offset)?;
            address[k] = code.len() + usize::try_from(offset).ok()?;
        }
        if code.is_empty() {
            code = block.code_buffer;
        } else {
            code.extend(block.code_buffer);
        }
    }
    Some((code, hot_len))
}
