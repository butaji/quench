//! Lane-body compile decisions: exit words and dependency subscriptions.

use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::*;
use crate::compiled::lane_method::{LaneMethodFacts, finish_lane_method};
use crate::compiled::lane_compile::dependencies::LaneDependencies;
use crate::compiled::lane_words::{frame_word, set_frame_word};
use crate::compiled_prelude::*;
use crate::compiled_ext_traits::*;
use quench_emit::codegen::entity::{SecondaryMap, packed_option::PackedOption};
use quench_emit::codegen::ir::{MemFlagsData, Signature, UserFuncName};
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
    CallCode, LoopCompile, OsrCompile, PendingOsrRegion, RegionCalls, RegionStart,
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
use crate::compiled::region_core::*;
use crate::compiled::guard_setup::*;
use crate::compiled::js_tier_methods::*;
use crate::compiled::tier_entry_api::*;

use crate::compiled_ext_traits::*;
use quench_runtime::Value;
use quench_runtime::code_dependencies::{DependentCode, PublishedCode, SlotDependency};
use quench_runtime::typed_ir::Type;
use quench_runtime::{library_surface::Heap, tier_surface::Object};

/// An entry leave's word is its own, and it resumes at the activation's first record.
#[test]
fn an_entry_leave_round_trips_and_resumes_at_the_first_record() {
    use quench_runtime::vm::engine_types::LaneExit;
    assert_eq!(LaneExit::decode(LaneExit::Entry.word()), LaneExit::Entry);
    assert_ne!(LaneExit::decode(LaneExit::Entry.word()), LaneExit::At(0));
    assert_eq!(LaneExit::Entry.resumed(), LaneExit::At(0));
    assert_eq!(LaneExit::At(3).resumed(), LaneExit::At(3));
}

/// A call through an entry cell that holds the stub enters no body: its status is its own
/// exit kind, which no loop or OSR root reads as a leave of its body, and the call resumes at
/// the first record.
#[test]
fn a_stub_entry_is_its_own_exit_kind_and_resumes_at_the_first_record() {
    use crate::compiled::entry_cell::EntryCell;
use quench_runtime::vm::engine_types::{BodyEntry, LaneExit};
    use quench_bjit::call_record::LANE_BODY_NOT_ENTERED;
    let stub: BodyEntry = unsafe { std::mem::transmute::<usize, BodyEntry>(EntryCell::stub()) };
    // SAFETY: the stub reads none of its arguments.
    let returned = unsafe { stub(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
    assert_eq!(returned.status, LANE_BODY_NOT_ENTERED);
    let exit = LaneExit::read(crate::compiled::entry_protocol::entry_call(0), returned.status, returned.value, || {
        unreachable!("a stub does not complete")
    });
    assert_eq!(exit, LaneExit::Stub);
    assert_ne!(exit, LaneExit::Entry);
    assert_ne!(exit, LaneExit::At(0));
    assert_eq!(exit.resumed(), LaneExit::At(0));
}

/// A receiver leaving its shape keeps a lane body's code (its field reads guard the
/// shape at each use); a holder leaving its shape retires it (its layout is read unguarded).
#[test]
fn lane_dependencies_retire_at_holder_departures_only() {
    for (holder, retires) in [(false, false), (true, true)] {
        let mut heap = Heap::new();
        heap.track_slot_representations(&[(0, None), (1, None), (1, None)]);
        let (storage, values) = heap.initial_object_storage(1, &[Value::integer(1)], false);
        let object = heap.alloc_object(Object::with_property_storage(Value::NULL, storage, values));
        let dependencies = LaneDependencies {
            slots: vec![SlotDependency {
                shape: 1,
                slot: 0,
                ty: Type::INT32,
                layout: None,
            }],
            departure_shapes: if holder {
                vec![quench_rows::Dep::shape(quench_edge::ShapeId::from_raw(1))]
            } else {
                Vec::new()
            },
            field_caches: Vec::new(),
            callees: Vec::new(),
        };
        let code: Rc<dyn DependentCode> = Rc::new(PublishedCode::new(()));
        assert!(subscribe_facts(&dependencies, &Default::default(), &mut heap, &code));
        heap.set_object_shape(object, 2);
        assert_eq!(code.is_published(), !retires, "holder={holder}");
    }
}

/// Code that folded a fact read through a prototype chain (`StableFacts::chains`) holds the
/// layouts of that chain's prototypes, not of every prototype: a layout change off the chain
/// leaves it standing; a change of a link's prototype on it, a link's death or an event no
/// prototype names (a shape compaction, a collection that may reuse a record) retires it.
/// Records the facts `dependencies` and `stable` rest on over `heap`, and subscribes `code` to them, as a publication
/// does.
fn subscribe_facts(
    dependencies: &LaneDependencies,
    stable: &crate::compiled::region_facts::StableFacts,
    heap: &mut Heap,
    code: &Rc<dyn DependentCode>,
) -> bool {
    let mut facts = quench_runtime::vm::tier_queries::FactWatch::of(heap);
    let mut stamps = quench_rows::Stamps::default();
    dependencies.record(stable, &mut facts, &mut stamps) && facts.subscribe_stamps(stamps.as_slice(), code)
}

/// Subscribes a published code to the prototype chain `chain` of the heap's objects, and returns it.
fn subscribed(
    heap: &mut Heap,
    chain: quench_runtime::code_dependencies::PrototypeChain,
) -> Rc<PublishedCode<()>> {
    let code = Rc::new(PublishedCode::new(()));
    let reader: Rc<dyn DependentCode> = code.clone();
    let stable = crate::compiled::region_facts::StableFacts {
        chains: Box::new([chain]),
        ..Default::default()
    };
    assert!(subscribe_facts(&LaneDependencies::default(), &stable, heap, &reader));
    code
}

#[test]
fn chain_dependencies_retire_at_their_own_prototypes_only() {
    use quench_runtime::code_dependencies::PrototypeChain;
    let mut heap = Heap::new();
    heap.track_slot_representations(&[(0, None), (1, None), (1, None)]);
    let object = |heap: &mut Heap, proto: Value| {
        let (storage, values) = heap.initial_object_storage(1, &[Value::integer(1)], false);
        heap.alloc_object(Object::with_property_storage(proto, storage, values))
    };
    let holder = object(&mut heap, Value::NULL);
    let middle = object(&mut heap, holder);
    let other = object(&mut heap, Value::NULL);
    heap.mark_prototype(other);
    middle_link_retires_only_its_code(&mut heap, middle, other);
    holder_chain_survives_middle_shape(&mut heap, holder, middle);
    let code = subscribed(
        &mut heap,
        PrototypeChain {
            link: quench_runtime::tier_surface::ProtoLink::of(middle).bits(),
            depth: 1,
        },
    );
    heap.dependencies_mut().retire_cells();
    assert!(
        !code.is_published(),
        "an event no prototype names retires the code"
    );
}

/// A chain through `middle` to a `holder`: its code retires when `middle`'s prototype changes, and
/// survives the layout change of an unrelated prototype.
fn middle_link_retires_only_its_code(heap: &mut Heap, middle: Value, other: Value) {
    use quench_runtime::code_dependencies::PrototypeChain;
    let through_middle = PrototypeChain {
        link: quench_runtime::tier_surface::ProtoLink::of(middle).bits(),
        depth: 2,
    };
    let code = subscribed(heap, through_middle);
    heap.set_object_shape(other, 2);
    assert!(heap.object_was_used_as_prototype(other));
    assert!(
        code.is_published(),
        "another prototype's layout change leaves the code"
    );
    heap.set_object_proto(middle, Value::NULL).unwrap();
    assert!(
        !code.is_published(),
        "a link's new prototype retires the code"
    );
}

/// A chain to `holder` whose code survives a layout change of `middle`, which no longer lies above
/// the holder, and retires when the holder's own watch is released.
fn holder_chain_survives_middle_shape(heap: &mut Heap, holder: Value, middle: Value) {
    use quench_runtime::code_dependencies::PrototypeChain;
    let at_holder = PrototypeChain {
        link: quench_runtime::tier_surface::ProtoLink::of(holder).bits(),
        depth: 1,
    };
    let code = subscribed(heap, at_holder);
    heap.set_object_shape(middle, 2);
    assert!(
        code.is_published(),
        "a prototype no longer above the holder changes nothing it read"
    );
    let subject = heap.object_watched_subject(holder).unwrap();
    heap.dependencies_mut().release(subject);
    assert!(!code.is_published(), "a link's death retires the code");
}
