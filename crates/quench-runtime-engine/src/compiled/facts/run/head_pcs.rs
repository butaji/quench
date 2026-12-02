use super::*;

/// The PCs a row may be held at: the entry, the leaders, every jump's target and conditional
/// fallthrough, and every handler an exception edge enters.
// HAND-WRITTEN [Meaning CompareJump]
// Why: tests the CompareJump meaning on each instruction to mark its jump target a head, instead of the control flow layout.
// Delete by: the control flow layout of the staged row covers CompareJump (staged/meaning.rs), so this meaning test is dropped.
pub(super) fn heads(text: &Text<'_>) -> Vec<usize> {
    let length = text.instructions.len();
    let mut heads: quench_runtime::dataflow::BitSet = text.leaders.clone();
    let mut add = |pc: usize| {
        if pc < length {
            heads.insert(pc);
        }
    };
    add(text.entry);
    for (pc, instruction) in text.instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        if layout.jumps()
            || quench_runtime::staged::meaning::means(
                instruction,
                quench_runtime::staged::meaning::Meaning::CompareJump,
            )
        {
            add(instruction.jump_target() as usize);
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
