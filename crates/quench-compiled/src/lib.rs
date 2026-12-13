//! The compiled tiers (`compiled`, `js_compiled`, AOT images, native objects, the native regexp
//! search): a layer crate between the VM core and the lane (`quench-runtime-engine`). They reach
//! the lane only through link-time entries (`compiled::lane_interface`), so a lane edit never
//! rebuilds this crate, and each crate's rustc stays small.
#![deny(warnings)]
// Without the base JIT the compiled tiers are unreachable: an image of static support interprets.
#![cfg_attr(
    not(feature = "jit"),
    allow(dead_code, unused_imports, unused_variables, unused_mut)
)]
#![allow(private_interfaces, private_bounds)]
#![feature(thread_local)]
#![feature(stmt_expr_attributes)]

pub mod aot_image;
pub mod compiled;
pub mod jit_backend;
pub mod js_compiled;
pub mod lifted;
pub mod native_object;
pub mod native_program;
#[cfg(feature = "jit")]
pub mod regexp_native;
pub mod symbol_words;

/// What the compiled tiers see: the VM core, the layer modules other than the lane, and their
/// extension traits. `engine_prelude` adds the lane (`dispatch_fast`) on top for the lane's own modules.
#[allow(unused_imports)]
pub mod compiled_prelude {
    pub use crate::lifted::*;
    pub use quench_runtime::vm::*;
    // The names the VM core's modules import (`quench-runtime/src/vm.rs`), which its submodules saw.
    pub use crate::aot_image;
    pub use crate::compiled;
    pub use crate::compiled::CompiledJsTierInline;
    pub use crate::compiled::CompiledJsTierVm;
    pub use crate::compiled::CompiledVm;
    pub use crate::compiled::CompiledVm2;
    pub use crate::compiled::CompiledVm3;
    pub use crate::compiled::CompiledVm4;
    pub use crate::compiled::CompiledVm5;
    pub use crate::compiled::ahead_images::CompiledAheadImagesVm;
    pub use crate::compiled::ahead_images::CompiledAheadLanesVm;
    pub use crate::compiled::base_body::CompiledBaseBodyVm;
    pub use crate::compiled::instance_context::CompiledInstanceContextVm;
    pub use crate::compiled::lane_body_run::CompiledLaneBodyRunVm;
    pub use crate::compiled::lane_compile::CompiledLaneCompileVm;
    pub use crate::compiled::lane_sites::CompiledLaneSitesVm;
    pub use crate::compiled::osr_compile::calls::CompiledOsrCompileCallsVm;
    pub use crate::compiled::wasm_table_ops_stage::CompiledWasmTableOpsStageVm;
    pub use crate::compiled::{WasmCompileVm, WasmDriverVm, WasmOffersVm};
    pub use crate::js_compiled;
    pub use crate::native_object;
    pub use crate::native_program;
    pub use crate::native_program::NativeProgramVm;
    #[cfg(feature = "jit")]
    pub use crate::regexp_native;
    pub use quench_runtime::Value;
    pub use quench_runtime::bytecode::MAX_ARRAY_LENGTH;
    pub use quench_runtime::bytecode::{
        Atom, AtomTable, Constant, DispatchClass, FieldBase, Instr, LEXICAL_THIS_BINDING,
        NEW_TARGET_BINDING, Op, Operand, Register, ResidualProgram, WideInstruction,
    };
    pub use quench_runtime::host::{CapabilityId, Host, HostContext};
    pub use quench_runtime::staged::add_plan::{
        AddSite, Transition, concrete_add_property, concrete_set_function_name,
    };
    pub use quench_runtime::staged::field_cache_layout::FieldCacheWords;
    pub use quench_runtime::staged::layout_offsets::NATIVE_FIELD_CACHE_LAYOUT;
    pub use quench_runtime::tier_surface::{
        CallSiteLocation, CallSiteName, CallSiteRecord, Cell, CollectionStorage, FunctionKind,
        FunctionRecord, GcTraceKind, IteratorConsumer, IteratorHelper, IteratorKind,
        IteratorRecord, Native, Object, ProtoLink, ProxyKind, RootId, StackData, TypedArrayKind,
        WeakHandle,
    };
    pub use quench_runtime::tier_surface::{
        INHERITED_FIELD_CACHE_MAX_DEPTH, InheritedFieldAnswer, InheritedFieldCache,
    };
    pub use quench_runtime::units::MAX_SAFE_INTEGER;
    pub use quench_runtime::value::number_to_u32;
    pub use quench_runtime::vm::activation::frame_record::FrameRecord;
    pub use quench_runtime::vm::activation::{CallCompletion, CallContext, ConstructionTarget};
    pub use quench_runtime::vm::activation::{JobResume, JobRoot, TrapAccess, TrapCheck};
    pub use quench_runtime::vm::atom_set::{AtomSet, IndexAtoms};
    pub use quench_runtime::vm::atomics::Test262AgentState;
    pub use quench_runtime::vm::call_arguments::CallArguments;
    pub use quench_runtime::vm::call_printer::{freeze_call_sites, freeze_source_call_sites};
    pub use quench_runtime::vm::date::local_timezone_changed;
    pub use quench_runtime::vm::dispatch_frame::PendingGeneralCall;
    pub use quench_runtime::vm::engine_types::AHEAD_BUILD_ID_PREFIX;
    pub use quench_runtime::vm::engine_types::InstanceRecord;
    #[cfg(unix)]
    pub use quench_runtime::vm::engine_types::NativeFaultHandler;
    pub use quench_runtime::vm::engine_types::{AheadImages, ExecutionMode};
    pub use quench_runtime::vm::engine_types::{copy_arguments, fill_window as fill_registers};
    pub use quench_runtime::vm::error::{CompileFailureKind, JsError};
    pub use quench_runtime::vm::group_by::GroupByKind;
    pub use quench_runtime::vm::native_code::{IsaBaseline, NativeTarget};
    pub use quench_runtime::vm::json::json_literal_length;
    pub use quench_runtime::vm::lane_completion::LaneCompletion;
    #[cfg(feature = "native-execution")]
    pub use quench_runtime::vm::native_operands::NativeJsOperands;
    pub use quench_runtime::vm::object::AtomClass;
    pub use quench_runtime::vm::object_static::array_index;
    pub use quench_runtime::vm::pending_job::PendingJob;
    pub use quench_runtime::vm::program_store::ProgramId;
    pub use quench_runtime::vm::program_store::{ModuleImport, ProgramStore};
    pub use quench_runtime::vm::promise::PromiseRuntime;
    pub use quench_runtime::vm::property_definition::PropertyDefinitionKind;
    pub use quench_runtime::vm::property_key::PropertyKey;
    pub use quench_runtime::vm::proxy::ProxyTrap;
    pub use quench_runtime::vm::regexp::RegExpFlags;
    pub use quench_runtime::vm::root_bindings::RootBinding;
    pub use quench_runtime::vm::value_serializer::{
        HostObjectRead, SerializedValue, SharedWireInput, ValueDeserializer, ValueSerializer,
        WIRE_FORMAT_VERSION, WireInput, WireOutput, write_double, write_raw_bytes, write_uint32,
        write_uint64,
    };
    pub use quench_runtime::vm::value_serializer::{ReadHooks, WriteHooks};
    pub use quench_runtime::vm::var_owner::{EvalCaller, VarOwner};
    pub use quench_runtime::vm::wasm_exception::{js_tag_cell, js_tag_type};
    pub use quench_runtime::vm::well_known_symbols::{WellKnownSymbol, WellKnownSymbols};
    pub use quench_runtime::vm::wtf16::JsString;
    pub use rustc_hash::{FxHashMap, FxHashSet};
    pub use std::cell::OnceCell;
    pub use std::hash::{Hash, Hasher};
    pub use std::rc::Rc;
}

/// The extension traits the compiled tiers import. The lane's traits they call go through link-time entries
/// (`compiled::lane_interface`), so only the traits below the lane are listed here.
#[allow(unused_imports)]
pub mod compiled_ext_traits {
    pub use crate::compiled::lane_methods::AdmissionOps1 as _;
    pub use crate::compiled::lane_methods::CallEntryOps1 as _;
    pub use crate::compiled::lane_methods::OperandKindsOps1 as _;
    pub use crate::compiled::lane_methods::ScriptCallEntryOps as _;
    pub use crate::compiled::lane_methods::ScriptTargetSetOps as _;
    pub use crate::aot_image::AotImageOps1 as _;
    pub use crate::aot_image::base::BaseImageOps1 as _;
    pub use crate::aot_image::bound::BoundCallsOps1 as _;
    pub use crate::aot_image::live::LinkedTableOps1 as _;
    pub use crate::compiled::CallContextOps1 as _;
    pub use crate::compiled::CompiledJsFunctionOps1 as _;
    pub use crate::compiled::CompiledJsTierInline as _;
    pub use crate::compiled::CompiledJsTierVm as _;
    pub use crate::compiled::CompiledOsrRegionOps1 as _;
    pub use crate::compiled::CompiledProgramOps1 as _;
    pub use crate::compiled::CompiledVm as _;
    pub use crate::compiled::CompiledVm2 as _;
    pub use crate::compiled::CompiledVm3 as _;
    pub use crate::compiled::CompiledVm4 as _;
    pub use crate::compiled::CompiledVm5 as _;
    pub use crate::compiled::DirectTierEntryOps1 as _;
    pub use crate::compiled::EntryStampOps1 as _;
    pub use crate::compiled::JsStepDispatchInline as _;
    pub use crate::compiled::JsStepDispatchOps1 as _;
    pub use crate::compiled::JsStepDispatchOps2 as _;
    pub use crate::compiled::LaneExitOps1 as _;
    pub use crate::compiled::LaneMethodOps1 as _;
    pub use crate::compiled::ahead_images::AheadImagesOps1 as _;
    pub use crate::compiled::ahead_images::CompiledAheadImagesVm as _;
    pub use crate::compiled::ahead_images::CompiledAheadLanesVm as _;
    pub use crate::compiled::base_body::CompiledBaseBodyVm as _;
    pub use crate::compiled::base_body::LaneMethodOps2 as _;
    pub use crate::compiled::base_body::LaneMethodOps3 as _;
    pub use crate::compiled::base_region::resume::ResumeTableOps1 as _;
    pub use crate::compiled::base_region::sites::CompiledBaseRegionSitesVm as _;
    pub use crate::compiled::base_region::span::LiveOps1 as _;
    pub use crate::compiled::base_region::span::SpanOps1 as _;
    pub use crate::compiled::code_heap::BlockOps1 as _;
    pub use crate::compiled::code_heap::CodeMemoryOps1 as _;
    pub use crate::compiled::code_heap::views::ViewsOps1 as _;
    #[cfg(target_os = "linux")]
    pub use crate::compiled::code_heap::views::ViewsOps2 as _;
    #[cfg(target_vendor = "apple")]
    pub use crate::compiled::code_heap::views::ViewsOps3 as _;
    pub use crate::compiled::direct_callee::DirectCalleeOps1 as _;
    pub use crate::compiled::entry_cell::EntryCellOps1 as _;
    pub use crate::compiled::exit_protocol::ExitKindOps1 as _;
    pub use crate::compiled::exit_protocol::ExitTableOps1 as _;
    pub use crate::compiled::exit_protocol::LaneExitOps2 as _;
    pub use crate::compiled::exit_protocol::LoopRegionOps3 as _;
    pub use crate::compiled::fault_handler::NativeFaultHandlerOps1 as _;
    pub use crate::compiled::indirect_profile::CompiledProgramOps2 as _;
    pub use crate::compiled::indirect_profile::SiteHitsOps1 as _;
    pub use crate::compiled::instance_context::CallContextOps2 as _;
    pub use crate::compiled::instance_context::CompiledInstanceContextVm as _;
    pub use crate::compiled::instance_context::CompiledProgramOps3 as _;
    pub use crate::compiled::instance_context::InstanceContextOps1 as _;
    pub use crate::compiled::instance_context::InstanceRecordOps1 as _;
    pub use crate::compiled::instance_context::NativeRootsOps1 as _;
    pub use crate::compiled::lane_body_run::CompiledLaneBodyRunVm as _;
    pub use crate::compiled::lane_compile::CompiledLaneCompileVm as _;
    pub use crate::compiled::lane_compile::LaneMethodOps4 as _;
    pub use crate::compiled::lane_compile::dependencies::LaneDependenciesOps1 as _;
    pub use crate::compiled::lane_sites::CompiledLaneSitesVm as _;
    pub use crate::compiled::lane_sites::LaneSitesGlobalStores as _;
    pub use crate::compiled::lane_sites::LaneSitesNativeMembers as _;
    pub use crate::compiled::lane_storage::JsStepDispatchOps2 as _;
    pub use crate::compiled::lane_unit::CallTargetOps1 as _;
    pub use crate::compiled::lane_unit::InlinedCallOps1 as _;
    pub use crate::compiled::object_slots::InheritedConstantOps1 as _;
    pub use crate::compiled::object_slots::NativeFieldLoadOps1 as _;
    pub use crate::compiled::osr_compile::OsrFactsOps2 as _;
    pub use crate::compiled::osr_compile::PendingOsrRegionOps1 as _;
    pub use crate::compiled::osr_compile::calls::CallCodeOps1 as _;
    pub use crate::compiled::osr_compile::calls::CompiledOsrCompileCallsVm as _;
    pub use crate::compiled::osr_loop::FieldPathOps1 as _;
    pub use crate::compiled::osr_loop::FieldStoreOps1 as _;
    pub use crate::compiled::osr_loop::InliningOps1 as _;
    pub use crate::compiled::osr_loop::LoopRegionOps1 as _;
    pub use crate::compiled::osr_loop::LoopRegionOps2 as _;
    pub use crate::compiled::osr_loop::RegionAnalysisFailureOps1 as _;
    pub use crate::compiled::osr_loop::function::LoopRegionOps4 as _;
    pub use crate::compiled::osr_loop::receivers::FieldReceiverOps1 as _;
    pub use crate::compiled::region_facts::ElementViewsOps1 as _;
    pub use crate::compiled::wasm_table_ops_stage::CompiledWasmTableOpsStageVm as _;
    pub use crate::compiled::{WasmCompileVm as _, WasmDriverVm as _, WasmOffersVm as _};
    pub use crate::lifted::AheadImagesLifted160 as _;
    pub use crate::lifted::LaneViewLifted648 as _;
    pub use crate::native_program::NativeJsProgramOps1 as _;
    pub use crate::native_program::NativeProgramVm as _;
}
