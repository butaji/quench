//! The accessors every instruction layout shares: `layout_accessors!` generates both groups for
//! `WideInstruction` and `Instr`.

macro_rules! layout_accessors {
    ($instruction:ty) => {
        layout_result_accessors!($instruction);
        layout_operand_accessors!($instruction);
    };
}
