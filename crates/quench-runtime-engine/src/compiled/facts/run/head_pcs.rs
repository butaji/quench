use super::*;

/// The PCs a row may be held at: the entry, the leaders, every jump's target and conditional
/// fallthrough, and every handler an exception edge enters.
pub(super) fn heads(text: &Text<'_>) -> Vec<usize> {
    let length = text.instructions.len();
    let mut heads: quench_runtime::bitset::BitSet = text.leaders.clone();
    let mut add = |pc: usize| {
        if pc < length {
            heads.insert_growing(pc);
        }
    };
    add(text.entry);
    for (pc, instruction) in text.instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        let compared = quench_runtime::staged::meaning_facts::compare_jump_target(*instruction);
        if let Some(target) =
            compared.or_else(|| layout.jumps().then(|| instruction.jump_target() as usize))
        {
            add(target);
        }
        if layout == ControlFlowLayout::ConditionalJump {
            add(pc + 1);
        }
    }
    for &(_, target, _) in text.raises {
        add(target);
    }
    heads.iter().filter(|&pc| pc < length).collect()
}
