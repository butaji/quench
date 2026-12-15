//! Calls from the VM core into its engine layer (`quench-runtime-engine`: the lane handlers and
//! compiled tiers). Each is a link-time symbol the engine defines (`#[unsafe(no_mangle)]`), checked
//! against `signatures` there, so a signature change fails the engine's build.
#![allow(clippy::too_many_arguments)]
use super::engine_calls::define_engine_contract;
use super::engine_types::*;
use super::*;
use crate::bytecode::Function;

define_engine_contract! {
    extern_only {}
    traits {
        /// The engine methods of `AheadImages` the core calls.
        trait EngineAheadImages for AheadImages {
            mut_methods {}
            ref_methods {}
            assoc_methods {
                safe fn compile => quench_engine2_aheadimages_compile(program: &ResidualProgram) -> Result<AheadImages, String>;
                safe fn compile_wasm => quench_engine2_aheadimages_compile_wasm(vm: &Vm, id: ProgramId, program: &ResidualProgram, bindings: &[crate::WasmBindingType]) -> Result<AheadImages, String>;
            }
        }
        /// The engine methods of `LaneView` the core calls.
        trait EngineLaneView for LaneView {
            mut_methods {}
            ref_methods {
                safe fn invalidate_shape_bindings => quench_engine2_laneview_invalidate_shape_bindings() -> ();
            }
            assoc_methods {}
        }
    }
    free {
        safe fn function_candidate => quench_engine2_fn_function_candidate(function: &Function, program: &ResidualProgram) -> bool;
        safe fn pays_native_entry => quench_engine2_fn_pays_native_entry(body: &crate::bytecode::Function) -> bool;
        safe fn ahead_program_fingerprint => quench_engine2_fn_ahead_program_fingerprint(program: &ResidualProgram) -> u64;
        safe fn reserve_lane_scratch => quench_engine2_fn_reserve_lane_scratch(width: usize) -> ();
        safe fn is_call_rejection => quench_engine2_fn_is_call_rejection(opcode: u16) -> bool;
    }
}
