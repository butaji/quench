//! Installs the subset of lane handlers and superinstruction fusion needed by `quench-lua`.

#[cfg(feature = "lane")]
mod inner {
    use quench_layers::engine::{JitLaneRow, install_lane_fusion, install_lane_rows, lane_rows};
    use quench_runtime::bytecode::Op;

    const LUA_LANE_TABLE: &[(&'static JitLaneRow, Op)] = &[
        (&lane_rows::g0::R1, Op::CloneEnv),
        (&lane_rows::g0::R3, Op::LoadConst),
        (&lane_rows::g0::R4, Op::LoadLocal),
        (&lane_rows::g0::R5, Op::StoreLocal),
        (&lane_rows::g0::R9, Op::LoadCapture),
        (&lane_rows::g0::R10, Op::StoreCapture),
        (&lane_rows::g0::R11, Op::LoadName),
        (&lane_rows::g1::R8, Op::MakeClosure),
        (&lane_rows::g1::R9, Op::MakeArray),
        (&lane_rows::g1::R14, Op::MakeObject),
        (&lane_rows::g1::R15, Op::MakeObject2),
        (&lane_rows::g2::R0, Op::MakeObjectLiteral),
        (&lane_rows::g3::R5, Op::GetField),
        (&lane_rows::g3::R6, Op::GetIndex),
        (&lane_rows::g3::R12, Op::SetField),
        (&lane_rows::g3::R15, Op::SetIndex),
        (&lane_rows::g4::R0, Op::DefineArrayElement),
        (&lane_rows::g4::R1, Op::Binary),
        (&lane_rows::g4::R3, Op::Unary),
        (&lane_rows::g4::R8, Op::Move),
        (&lane_rows::g4::R9, Op::Call),
        (&lane_rows::g4::R10, Op::CallArray),
        (&lane_rows::g5::R0, Op::Jump),
        (&lane_rows::g5::R1, Op::JumpFalse),
        (&lane_rows::g5::R2, Op::JumpBinaryFalse),
        (&lane_rows::g5::R3, Op::Return),
        (&lane_rows::g5::R4, Op::Throw),
        (&lane_rows::g6::R0, Op::JumpTrue),
    ];

    const _: () = {
        let mut i = 0;
        while i < LUA_LANE_TABLE.len() {
            assert!(LUA_LANE_TABLE[i].0.opcode() == LUA_LANE_TABLE[i].1 as u16);
            i += 1;
        }
    };

    const LUA_LANE_ROWS: [&'static JitLaneRow; LUA_LANE_TABLE.len()] = {
        let mut rows = [LUA_LANE_TABLE[0].0; LUA_LANE_TABLE.len()];
        let mut i = 1;
        while i < LUA_LANE_TABLE.len() {
            rows[i] = LUA_LANE_TABLE[i].0;
            i += 1;
        }
        rows
    };

    pub(crate) fn install() {
        install_lane_rows(&LUA_LANE_ROWS);
        install_lane_fusion();
    }
}

#[cfg(not(feature = "lane"))]
mod inner {
    pub(crate) fn install() {}
}

pub(crate) fn install() {
    inner::install();
}
