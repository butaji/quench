//! Live-linker part: see `live`.

use super::*;

pub(super) use quench_runtime::vm::jit_backend::relocatable_code::{
    VENEER_BYTES, Veneers, veneers_at,
};

/// The stub space one lane body's placement may need (`link_lane_at`).
pub(crate) fn stub_bytes_in_lane(code: &RelocatableCode) -> usize {
    code.relocations
        .iter()
        .filter(|relocation| relocation.kind == cranelift_codegen::binemit::Reloc::Arm64Call)
        .count()
        * VENEER_BYTES
}

/// The stub space a block of `image` may need: one per `Arm64Call`, the costliest case.
pub(super) fn veneer_bytes(image: &AotImage) -> usize {
    image
        .functions
        .iter()
        .map(|function| {
            std::iter::once(&function.base.code)
                .chain(function.lane.as_ref().map(|lane| &lane.code))
                .map(|code| {
                    code.relocations
                        .iter()
                        .filter(|relocation| {
                            relocation.kind == cranelift_codegen::binemit::Reloc::Arm64Call
                        })
                        .count()
                })
                .sum::<usize>()
        })
        .sum::<usize>()
        * VENEER_BYTES
}
