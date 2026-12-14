//! An ahead lane body (`ahead_images`) published in a VM and run as the interpreter would.


use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::*;
use crate::compiled::lane_method::{LaneMethodFacts, finish_lane_method};
use crate::compiled::lane_compile::dependencies::LaneDependencies;
use crate::compiled::lane_words::{frame_word, set_frame_word};
use crate::compiled_prelude::*;
use crate::compiled_ext_traits::*;
use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
use cranelift_codegen::ir::{MemFlagsData, Signature, UserFuncName};
use quench_runtime::bytecode::{
    ControlFlowLayout, FieldLookup, Function, Operand, ResidualProgram, WideInstruction,
};
use quench_runtime::staged::ConcreteWasm;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::frame::{CONTEXT_BODY, CONTEXT_THIS};
use quench_runtime::staged::js_step_head::JsStepHead;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::staged::wasm::{Width, integer_binary};
use quench_runtime::staged::wasm_call::Call as WasmCall;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_operation::{Form, Operand as Right, WasmOperation};
use quench_runtime::staged::wasm_step::Step;
use std::ops::{Deref, DerefMut};
use tier_policy::Tiers;
use quench_runtime::staged::meaning::decoded;
use crate::compiled::exit_protocol::{ExitTable, RegionRun};
use crate::compiled::base_body::image_body;
use crate::compiled::lane_facts::bind_callees as bind_region_callees;
use crate::compiled::osr_compile::{
    CallCode, LoopCompile, OsrCompile, OsrOnline, PendingOsrRegion, RegionCalls, RegionStart,
    start_osr_region,
};
use quench_runtime::typed_ir;
use crate::compiled::region_facts::ElementViews;
use crate::compiled::region_facts::{inlines_in_loop, inlines_in_loop_call, native_method_call};
use crate::compiled::stencil_run::Crossing;
use quench_runtime::vm::tier_policy;
use crate::compiled::region_facts::RelocKind;
use crate::compiled::ahead_images::AheadImages;
use crate::compiled::ahead_images::{AHEAD_BUILD_ID_PREFIX, ahead_build_id, ahead_program_fingerprint};
use crate::compiled::lane_body_abi::{BodyEntry, BodyReturn};
use crate::compiled::lane_compile::{LaneBodyOutcome, LaneBodyStart};
use crate::compiled::instance_context::{InstanceContext, InstanceRecord, NativeRoots};
use crate::compiled::wasm_gc_allocate::allocating_reads;
use quench_runtime::vm::specializer::Specializer as _;
use crate::compiled::wasm_specializer::{WasmResidual, WasmSpecializer, WasmTierChoice};
use crate::compiled::lane_unit::{CallTarget, CalleeBinding, InlinedCall};
use crate::compiled::object_slots::NativeFieldLoad;
use crate::compiled::code_heap::CodeMemory;
use crate::compiled::direct_callee::{DirectCallee, DirectCandidates, frames_window, window_width};
use crate::compiled::lane_body_run::{BodyRun, CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
use crate::compiled::direct_call::direct_call;
use crate::compiled::eager::compile_eager_native;
use crate::compiled::wasm_callouts::*;
use crate::compiled::wasm_compile::*;
use crate::compiled::wasm_context::*;
use crate::compiled::wasm_driver::*;
use crate::compiled::wasm_emitter::*;
use crate::compiled::wasm_entries::*;
use crate::compiled::wasm_jit_modes::*;
use crate::compiled::wasm_offers::*;
use crate::compiled::wasm_plan::*;
use crate::compiled::wasm_program::*;
use crate::compiled::wasm_reference_callouts::*;
use crate::compiled::wasm_threading::*;
use crate::compiled::osr_loop::{
    CALLEE_CAPTURE, FieldReceiver, FieldUse, InlineFrame, InlineGuard, LoopEntry, LoopRegion,
    MethodCalls, Observation, RegionAnalysisFailure, RegionRejection, THIS_CAPTURE,
};
use crate::compiled::wasm_views::*;
use crate::compiled::field_emit_arrays::*;
use crate::compiled::field_emit_lanes::*;
use crate::compiled::lane_helpers::*;
use crate::compiled::lane_helpers::{define_lane_helper_symbols, native_js_lane_helpers};
use crate::compiled::lane_helper_facts::*;
use crate::compiled::plan_facts::*;
use crate::compiled::vm_status::*;
use crate::compiled::osr_entry_points::*;
use crate::compiled::numeric_runs::*;
use crate::compiled::js_entry_calls::*;
use crate::compiled::js_object_bases::*;
use crate::compiled::js_dispatch_entry::native_js_operation_entry_for;
use crate::compiled::js_dispatch_entry::*;
use crate::compiled::lane_body_context::*;
use crate::compiled::lane_method_facts::*;
use crate::compiled::lane_statuses::*;
use crate::compiled::pending_units::*;
use quench_runtime::vm::engine_types::ExecutionMode;
use quench_runtime::wasm::trap::COMPILED_TRAPS as TRAPS;
use crate::compiled::tier_policy::{
    JS_TIER_LANE_ENTRY_RECORDS, MAX_JIT_PROFILED_INDIRECT_TARGETS,
    MAX_JIT_ROOT_BYTECODES_PER_FUNCTION, MAX_JIT_ROOT_CODE_BYTES, MAX_JIT_ROOT_FUNCTIONS,
    MAX_UNROLL_FACTOR, THREAD_BUDGET, UNROLL_BUDGET, WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT,
};
use quench_runtime::vm::engine_types::JIT_NATIVE_ENTRY_SAMPLE_INTERVAL;
use quench_runtime::vm::engine_types::CallContext;
use quench_runtime::vm::engine_types::CallContextFields;
use quench_runtime::vm::engine_types::Raised;
use quench_runtime::vm::engine_types::ReferenceCallSiteCounts;
use quench_runtime::vm::engine_types::ReferenceCallTargetCounts;
use quench_runtime::vm::engine_types::ReferenceCallSiteDiagnostics;
use quench_runtime::vm::engine_types::WasmEntry;
use quench_runtime::vm::engine_types::NativeNumberResult;
use quench_runtime::vm::engine_types::CompiledFunction;
use quench_runtime::vm::engine_types::CompiledProgram;
use quench_runtime::vm::engine_types::WasmJitDiagnostics;
use crate::compiled::program_counts::*;
use crate::compiled::diagnostics::*;
use quench_runtime::vm::engine_types::CompiledOsrRegion;
use quench_runtime::vm::engine_types::EntryStamp;
use crate::compiled::osr_region_ext::*;
use crate::compiled::lane_method_ext::*;
use quench_emit::jit_backend::NativeCompileRejection;
use quench_runtime::vm::engine_types::CompiledJsFunction;
use quench_runtime::vm::engine_types::JsNativeStep;
use quench_runtime::vm::engine_types::JsStepDispatch;
use quench_runtime::vm::engine_types::LaneMethod;
use quench_runtime::vm::engine_types::PublishedLaneMethod;
use quench_runtime::vm::engine_types::LaneExit;
use crate::compiled::lane_callouts::*;
use crate::compiled::lane_bookkeeping::*;
use crate::compiled::js_step_state::*;
use quench_runtime::vm::engine_types::StaticJsOperation;
use quench_runtime::vm::engine_types::NativeJsOperationEntry;
use quench_bjit::call_record::NATIVE_JS_STOPPED;
use crate::compiled::js_function_ext::*;
use crate::compiled::region_core::*;
use crate::compiled::guard_setup::*;
use crate::compiled::js_tier_methods::*;
use crate::compiled::tier_entry_api::*;

use crate::compiled::lane_compile::*;

mod tests {
    use crate::compiled_ext_traits::*;
    use quench_runtime::vm::engine_types::AheadImages;
    use crate::compiled::lane_compile::*;
    use quench_runtime::test_host::TestHost;
    use quench_runtime::test_support::on_compile_stack;

    /// An ahead image of a sum and a field read serves the loading VM: the program prints what
    /// the interpreter prints, and the image's base body of `add` has records control enters.
    #[test]
    fn an_ahead_lane_body_runs_as_the_interpreter_does() {
        on_compile_stack(|| {
            let source = "var o = {x: 7}; function get(p){return p.x;} function add(a,b){return a+b;}\n\
                print(add(2,3.5)); print(get(o));";
            let program = quench_runtime::Engine::specialize(source, "ahead-body.js").unwrap();
            let images = AheadImages::compile(&program).unwrap();
            let add = program
                .functions
                .iter()
                .position(|body| {
                    body.header()
                        .name
                        .is_some_and(|atom| &program.atoms[atom as usize] == "add")
                })
                .unwrap();
            let base = &images
                .image
                .functions
                .iter()
                .find(|function| function.id as usize == add)
                .expect("an image function for add")
                .base;
            assert!(
                base.pc_offsets.iter().any(|offset| *offset != u32::MAX),
                "the base body of add has an entry at some pc"
            );
            let expected = output_with(source, None);
            assert_eq!(expected, ["5.5", "7"]);
            assert_eq!(output_with(source, Some(&images.to_bytes())), expected);
        });
    }

    /// The program's output with `images` loaded (none: the interpreter alone), the functions
    /// run hot enough that a compile would publish their bodies.
    fn output_with(source: &str, images: Option<&[u8]>) -> Vec<String> {
        let program = quench_runtime::Engine::specialize(source, "ahead-run.js").unwrap();
        let lines = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut vm = quench_runtime::test_support::vm(TestHost::writing_to(lines.clone()));
        if let Some(file) = images {
            vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
            vm.load_ahead_images(AheadImages::from_bytes(file).unwrap())
                .expect("ahead image links");
        }
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();

        lines.borrow().clone()
    }

    /// An ahead-compiled numeric function and a property-reading function print what the
    /// interpreter prints, whichever of their guards leave for the generic path.
    #[test]
    fn ahead_compiled_numeric_and_property_functions_match_the_interpreter() {
        on_compile_stack(|| {
            let source = "function mix(a,b){let t=0;for(let i=0;i<a;i=i+1){t=t+i*b-(i%3);}return t;}\n\
                function read(p){return p.x+p.y;}\n\
                let o={x:1.5,y:2};let total=0;\n\
                for(let i=0;i<3000;i=i+1){total=total+mix(10,0.5)+read(o);}\n\
                print(total);print(mix(7,3));print(read({x:'a',y:1}));print(read({y:4,x:6}));";
            let program = quench_runtime::Engine::specialize(source, "ahead-run.js").unwrap();
            let images = AheadImages::compile(&program).unwrap();
            assert!(
                !images.is_empty(),
                "the numeric function has an ahead image"
            );
            let expected = output_with(source, None);
            assert_eq!(expected.len(), 4);
            assert_eq!(output_with(source, Some(&images.to_bytes())), expected);
        });
    }

    /// A VM keeps the loaded images only for the program they were compiled from.
    #[test]
    fn ahead_images_serve_only_the_program_they_were_compiled_from() {
        on_compile_stack(|| {
            let program =
                quench_runtime::Engine::specialize("function add(a,b){return a+b;}", "ahead-a.js")
                    .unwrap();
            let other =
                quench_runtime::Engine::specialize("function add(a,b){return a-b;}", "ahead-b.js")
                    .unwrap();
            let file = AheadImages::compile(&program).unwrap().to_bytes();
            for (served, expected) in [(&program, true), (&other, false)] {
                let mut vm = quench_runtime::test_support::vm(TestHost::default());
                vm.load_ahead_images(AheadImages::from_bytes(&file).unwrap())
                    .expect("ahead image links");
                assert_eq!(
                    vm.programs
                        .ahead_images(quench_runtime::vm::program_store::ProgramId::MAIN, served)
                        .is_some(),
                    expected
                );
            }
        });
    }

    /// An image file from another build (its header differs) is not read at all.
    #[test]
    fn images_of_another_build_are_rejected() {
        on_compile_stack(|| {
            let program =
                quench_runtime::Engine::specialize("function add(a,b){return a+b;}", "ahead-a.js")
                    .unwrap();
            let mut file = AheadImages::compile(&program).unwrap().to_bytes();
            assert!(AheadImages::from_bytes(&file).is_ok());
            file[8] ^= 1;
            assert!(AheadImages::from_bytes(&file).is_err());
        });
    }

    /// A body that names atoms (a store) names them by symbol: the loading VM
    /// numbers them itself, so the program prints what the interpreter prints.
    #[test]
    fn an_ahead_body_resolves_the_atoms_it_names_in_the_loading_vm() {
        on_compile_stack(|| {
            let source = "globalThis.o = {}; function put(p){p.value = 6; return p.value;}\n\
                for (var i = 0; i < 3000; i++) put(o); print(put(o)); print(o.value);";
            let program = quench_runtime::Engine::specialize(source, "ahead-atoms.js").unwrap();
            let file = AheadImages::compile(&program).unwrap().to_bytes();
            let expected = output_with(source, None);
            assert_eq!(expected, ["6", "6"]);
            assert_eq!(output_with(source, Some(&file)), expected);
        });
    }
}
