//! Cranelift-backed compiled tiers for the shared VM.
//!
//! In Ershov's terms the lane's per-instruction semantics have two readings.
//! The lane handlers interpret them; this module is their generating
//! extension: for each instruction it emits the same meaning as Cranelift IR,
//! with every operand the residual already fixes (register numbers,
//! immediates, constants, jump targets, callees) folded in. Running it over a
//! function's residual bytecode is Futamura's first projection, the
//! interpreter specialized to that function; what specialization removes is
//! exactly what the program fixed: dispatch, operand decoding, value tags
//! (i32 and i64 stay unboxed), the register file (registers become SSA
//! variables) and the per-run memory-view resolution.
//!
//! Each operator keeps one semantic authority. Integer operators come from
//! the integer, float and conversion selectors of `quench_runtime::wasm` (an i32
//! operator is its i64 namesake at the narrower width), memory accesses from
//! `MemoryLoad`/`MemoryStore`, traps from `WasmTrap`. A function compiles only
//! when every instruction it can reach has a compiled denotation and every
//! function it calls compiles; anything else stays interpreted, so the mode
//! never changes behavior, only speed. Compiled code never allocates or
//! collects itself and holds no heap roots: values cross its boundary in
//! their Wasm encoding, a trap leaves as a status that becomes the
//! interpreter's `WasmTrap`, and an imported call is a callout through which
//! the VM makes the call exactly as the interpreter would (`import_callout`).

#[allow(unused_imports)]
use crate::ext_traits::*;
use tier_policy::Tiers;
use crate::dispatch_fast::{frame_word, set_frame_word, Activation};
use quench_runtime::staged::frame::{CONTEXT_BODY, CONTEXT_THIS};
use crate::engine_prelude::*;
use quench_runtime::bytecode::{Traits,
    ControlFlowLayout, FieldLookup, Function, Operand, OperandKind, ResidualProgram,
    WideInstruction,
};
use quench_runtime::staged::wasm_call::Call as WasmCall;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_step::Step;
use quench_runtime::staged::machine::{MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage};
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::wasm::{Width, integer_binary};
use quench_runtime::staged::wasm_operation::{Form, Operand as Right, WasmOperation};
use quench_runtime::staged::ConcreteWasm;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, MemFlagsData, Signature, UserFuncName, types};
#[cfg(test)]
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_frontend::{FunctionBuilder, Variable};
#[cfg(test)]
use cranelift_frontend::FunctionBuilderContext;
use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use quench_runtime::staged::js_step_head::JsStepHead;

/// The staged operation a record decodes to, with no constants or sites resolved: what a
/// tier's analysis asks of a record instead of naming its opcode (`Operation::decode`).
#[inline]
pub(crate) fn decoded(instruction: impl std::borrow::Borrow<quench_runtime::bytecode::WideInstruction>) -> Option<quench_runtime::staged::Operation<(), ()>> {
    quench_runtime::staged::Operation::decode(*instruction.borrow(), quench_runtime::staged::DecodeContext::EMPTY)
}

/// The staged operation a record makes apart from how its result completes the frame (its result
/// flags), with no constants or sites resolved (`Operation::decode_completed`): what a tier that
/// completes the result itself asks instead of naming the opcode.
#[inline]
pub(crate) fn decoded_completed(instruction: impl std::borrow::Borrow<quench_runtime::bytecode::WideInstruction>) -> Option<quench_runtime::staged::Operation<(), ()>> {
    quench_runtime::staged::Operation::decode_completed(*instruction.borrow(), quench_runtime::staged::DecodeContext::EMPTY).map(|(operation, _)| operation)
}

/// The staged operation a record performs, whatever completion its result flags ask (a result
/// that also returns from the frame or writes `this`): what an analysis asks of a record when the
/// question is the operation, not how the frame completes. `decoded` declines a flagged record,
/// whose row a tier makes through its completion.
#[inline]
pub(crate) fn performed(instruction: impl std::borrow::Borrow<quench_runtime::bytecode::WideInstruction>) -> Option<quench_runtime::staged::Operation<(), ()>> {
    let instruction = *instruction.borrow();
    let plain = if instruction.op().field_layout(quench_runtime::bytecode::InstructionField::A) == quench_runtime::bytecode::FieldLayout::ResultRegister {
        quench_runtime::bytecode::WideInstruction::new(instruction.op(), instruction.a() & quench_runtime::bytecode::REGISTER_MASK,
            instruction.b(), instruction.c(), instruction.imm())
    } else { instruction };
    decoded(plain)
}
/// What an instruction means to the compiled tiers, classified from the shared decode (`staged/meaning_compiled.rs`).
#[path = "compiled/meaning_compiled.rs"]
pub(crate) mod meaning_compiled;
#[path = "compiled/slow_paths.rs"] pub(crate) mod slow_paths;

/// The Number unary operation a record denotes with its operator (`NumberUnary::from_js_instruction`
/// asked of the record's opcode), so a tier passes the record and names no opcode.
#[inline]
pub(crate) fn number_unary(instruction: WideInstruction, operator: u32) -> Option<operations::NumberUnary> {
    operations::NumberUnary::from_js_instruction(instruction.op(), operator)
}

/// The signed int32 bitwise operation a record denotes with its operator (`NumberBitwise::from_js_instruction`
/// asked of the record's opcode).
#[inline]
pub(crate) fn number_bitwise(instruction: WideInstruction, operator: u32) -> Option<operations::NumberBitwise> {
    operations::NumberBitwise::from_js_instruction(instruction.op(), operator)
}

/// The Number arithmetic operation a record denotes with its operator (`NumberArithmetic::from_js_instruction`
/// asked of the record's opcode).
#[inline]
pub(crate) fn number_arithmetic(instruction: WideInstruction, operator: u32) -> Option<operations::NumberArithmetic> {
    operations::NumberArithmetic::from_js_instruction(instruction.op(), operator)
}

#[path = "compiled/osr_loop.rs"]
pub(crate) mod osr_loop;
pub(crate) mod call_signature;
pub(crate) mod exit_protocol;
pub(crate) mod fallback_sites;
pub(crate) mod entry_protocol;
pub(crate) mod region_lend;
pub(crate) use exit_protocol::{ExitFact, ExitTable, RegionRun};
pub mod osr_compile; pub(crate) mod osr_lane; pub(crate) mod base_region; pub(crate) mod base_body; pub(crate) use base_body::image_body; pub(crate) mod base_rows; pub(crate) mod stencil_run; use stencil_run::Crossing;
pub(crate) use osr_compile::{start_osr_region, RegionStart, CallCode, OsrCompile, OsrOnline, PendingOsrRegion, RegionCalls};
#[cfg(feature = "jit")]
pub(crate) use osr_compile::compile_osr_region;
pub(crate) use lane_compile::FactTables;
pub(crate) use lane_facts::bind_callees as bind_region_callees;
pub(crate) use lane_region::ElementViews;
pub(crate) use lane_region::{inlines_in_loop, inlines_in_loop_call, native_method_call};
use quench_runtime::typed_ir;

#[path = "compiled/facts.rs"]
pub(crate) mod facts;
pub use quench_runtime::vm::tier_policy;
#[cfg(test)]
pub(crate) mod stable_fact_tests;
#[path = "compiled/lane_region.rs"]
pub(crate) mod lane_region;
pub(crate) use lane_region::relocs::RelocKind;
pub(crate) mod declared_checks;
#[path = "compiled/emit_machine.rs"]
pub(crate) mod emit_machine;
#[path = "compiled/lane_unit.rs"]
pub(crate) mod lane_unit;
pub(crate) mod admission;
#[cfg(all(test, feature = "aot"))]
#[path = "compiled/lane_unit_polymorphic_tests.rs"]
pub(crate) mod lane_unit_polymorphic_tests;
#[path = "compiled/lane_sites.rs"]
pub(crate) mod lane_sites;
#[path = "compiled/lane_allocations.rs"] pub(crate) mod lane_allocations;
use lane_allocations::{binary_in_lane, collection_lookup_in_lane, concat_pair_in_lane, flatten_string_in_lane, scalar_native_in_lane, new_array_in_lane, new_closure_in_lane, new_concat_in_lane, new_const_array_in_lane, compiled_new_object, new_object_literal_in_lane, new_object_pair_in_lane, lane_new_regexp, new_template_in_lane};
#[path = "compiled/lane_compile.rs"]
pub(crate) mod lane_compile;
#[path = "compiled/lane_method.rs"] pub(crate) mod lane_method;
#[path = "compiled/site_posterior.rs"]
pub(crate) mod site_posterior;
#[path = "compiled/entry_cell.rs"] pub(crate) mod entry_cell;
#[path = "compiled/numeric_image.rs"] pub(crate) mod numeric_image; #[cfg(test)] pub(crate) use numeric_image::compile_js_typed_numeric_region;
pub(crate) use numeric_image::NumericImage;
#[path = "compiled/ahead_images.rs"] pub(crate) mod ahead_images; pub use ahead_images::AheadImages; pub(crate) use ahead_images::closed_lane_image;
pub use ahead_images::{AHEAD_BUILD_ID, AHEAD_BUILD_ID_PREFIX, ahead_program_fingerprint};
#[path = "compiled/lane_body_abi.rs"] pub(crate) mod lane_body_abi; use lane_body_abi::{BodyEntry, BodyReturn};
#[path = "compiled/lane_facts.rs"]
pub(crate) mod lane_facts;
#[path = "compiled/tier_model.rs"] pub(crate) mod tier_model;
#[path = "compiled/loop_model.rs"] pub(crate) mod loop_model;
#[path = "compiled/loop_tier_up.rs"] pub(crate) mod loop_tier_up;
pub(crate) use lane_compile::{LaneBodyOutcome, LaneBodyWork, PendingLaneMethod};
#[path = "compiled/static_loops.rs"]
pub(crate) mod static_loops;
#[path = "compiled/wasm_callable.rs"]
pub(crate) mod wasm_callable;
pub(crate) mod wasm_growth;
#[path = "compiled/wasm_stage.rs"]
pub(crate) mod wasm_stage;
pub(crate) mod wasm_instance_stage;
pub(crate) mod instance_context;
pub(crate) mod indirect_profile;
pub use instance_context::{InstanceContext, InstanceRecord, NativeRoots};
#[cfg(test)]
pub(crate) mod wasm_global_tests;
pub(crate) mod wasm_memory_stage;
pub(crate) mod wasm_flow_stage;
pub(crate) mod wasm_call_stage;
pub(crate) mod wasm_table_stage;
pub(crate) mod wasm_table_ops_stage;
pub(crate) mod wasm_gc_stage;
pub(crate) mod wasm_gc_allocate;
use self::wasm_gc_allocate::allocating_reads;
pub(crate) mod wasm_exception_stage;
pub(crate) mod wasm_catch;
pub(crate) mod plan_report; pub(crate) mod body_views;
pub(crate) mod wasm_gc_callout;
pub(crate) mod wasm_instance_switch;
pub(crate) mod wasm_roots;
pub(crate) mod wasm_simd_stage;
// The one stitcher every b-jit family places its rows through.
pub(crate) mod stitcher;
// `--b-jit` enters a module's functions through their stitched rows (`stitched_entry`).
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_stitch;
pub(crate) mod wasm_specializer;
// An AOT image's Wasm functions: their stitched rows, planned from the module's declarations.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_image;
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_world;
use wasm_specializer::{WasmResidual, WasmSpecializer, WasmTierChoice};
use quench_runtime::vm::specializer::Specializer as _;
/// The b-jit's Wasm codes equal the runtime's values (compile-time checks only).
pub(crate) mod wasm_codes_check;
pub(crate) mod wasm_call_vm;
pub(crate) use lane_unit::{CalleeBinding, CallTarget, InlinedCall};
#[cfg(test)]
pub(crate) use lane_unit::static_call_targets;
/// `emit` with its guards exempt from the forced-deopt switch: the status dispatch of a call
/// protocol is no speculation (`forced_miss::exempt`).
#[inline(always)]
fn unforced<T>(emit: impl FnOnce() -> T) -> T {
    #[cfg(test)]
    return forced_miss::exempt(emit);
    #[cfg(not(test))]
    emit()
}
/// The forced-deopt switch (R26): a test arms the Nth guard `emit_js_guard` emits on this
/// thread, which then always leaves through its exit; tests compile on the running thread.
#[cfg(test)]
pub(crate) mod forced_miss {
    use std::cell::Cell;
    thread_local! {
        static STATE: Cell<(Option<usize>, usize)> = const { Cell::new((None, 0)) };
        static EXEMPT: Cell<bool> = const { Cell::new(false) };
    }
    /// Runs `emit`, whose guards are not deopt points: they dispatch on a status the code
    /// already holds, which no speculation could make fail, so they are neither counted nor forced.
    pub(crate) fn exempt<T>(emit: impl FnOnce() -> T) -> T {
        let outer = EXEMPT.replace(true);
        let result = emit();
        EXEMPT.set(outer);
        result
    }
    /// Counts guards from zero; `Some(n)` forces the nth, `None` only counts.
    pub(crate) fn arm(forced: Option<usize>) { STATE.with(|state| state.set((forced, 0))); }
    /// Guards emitted since `arm`.
    pub(crate) fn emitted() -> usize { STATE.with(|state| state.get().1) }
    pub(crate) fn next() -> bool {
        if EXEMPT.get() { return false; }
        STATE.with(|state| {
            let (forced, count) = state.get();
            state.set((forced, count + 1));
            forced == Some(count)
        })
    }
}
/// The successor a guard-shaped branch takes when its condition holds: the forced-deopt switch
/// makes a test-armed guard take `fail` instead. Sites call it in place of `ok`.
#[inline(always)]
fn forced_or(ok: ir::Block, fail: ir::Block) -> ir::Block {
    #[cfg(test)]
    if forced_miss::next() { return fail; }
    #[cfg(not(test))]
    let _ = fail;
    ok
}
pub(crate) mod object_slots;
/// The closed-world projection: staged rows over an AOT image's Static facts.
pub mod closed;
pub mod closed_code;
pub(crate) mod regions;
pub(crate) use object_slots::NativeFieldLoad;
pub(crate) mod residuals;
pub(crate) mod code_heap;
pub(crate) use code_heap::CodeMemory;
#[path = "compiled/direct_call.rs"]
pub(crate) mod direct_call;
pub(crate) mod direct_callee;
pub(crate) use direct_callee::{frames_window, window_width, DirectCallee, DirectCandidates};
#[path = "compiled/lane_storage.rs"]
pub(crate) mod lane_storage;
pub(crate) mod lane_body_run;
pub(crate) use lane_body_run::{BodyRun, CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
#[path = "compiled/general_elements.rs"]
pub(crate) mod general_elements;
#[path = "compiled/frameless.rs"]
pub(crate) mod frameless;
#[path = "compiled/constructions.rs"]
pub(crate) mod constructions;
pub(crate) mod function_binding;
use function_binding::{admitted_function_binding_in_lane, function_binding_in_lane};
pub(crate) mod general_store;
use direct_call::direct_call;
#[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")))]
pub(crate) mod guard_aarch64;
pub(crate) mod eager;
pub(crate) mod frozen;
#[cfg(feature = "native-execution")]
pub(crate) mod semantic_stop;
pub(crate) use frozen::ClosedFrozen;
pub(crate) use eager::compile_eager_native;
#[cfg(unix)]
#[path = "compiled/fault_handler.rs"]
pub(crate) mod fault_handler;

// The Wasm compiler and its driver, one file per stage.
mod wasm_analysis;
mod wasm_build;
mod wasm_callouts;
pub(crate) use wasm_callouts::*;
mod wasm_compile;
use wasm_compile::*;
mod wasm_context;
pub use wasm_context::*;
mod wasm_control_flow;
mod wasm_driver;
pub use wasm_driver::*;
mod wasm_emitter;
pub(crate) use wasm_emitter::*;
mod wasm_entries;
pub(crate) use wasm_entries::*;
mod wasm_jit_modes;
pub(crate) use wasm_jit_modes::*;
mod wasm_offers;
pub use wasm_offers::*;
mod wasm_plan;
pub(crate) use wasm_plan::*;
mod wasm_program;
pub use wasm_program::*;
mod wasm_reference_callouts;
use wasm_reference_callouts::*;
mod wasm_threading;
use wasm_threading::*;
mod wasm_views;
mod js_semantic_callouts;
#[cfg(feature = "native-execution")]
pub use js_semantic_callouts::{js_semantic_callout_with, native_js_operation_entry};
#[cfg(feature = "native-execution")]
use js_semantic_callouts::js_semantic_callout;
pub(crate) use wasm_views::*;
#[cfg(unix)]
pub use fault_handler::NativeFaultHandler;
pub(crate) use osr_loop::{
    CALLEE_CAPTURE, THIS_CAPTURE,
    FieldReceiver, FieldUse, CalleeSource, InlineCallee, InlineFrame, InlineGuard, LoopEntry, LoopRegion,
    MethodCalls, Observation, RegionAnalysisFailure, RegionRejection,
};

pub(crate) use quench_runtime::staged::Domain as NumberRelationDomain;

/// The most records a native function body covers.
const MAX_NATIVE_RECORDS: usize = quench_bjit::call_record::GENERAL_DISPATCH_BLOCKS as usize;
/// One word of the frame context, in bytes.
const FRAME_WORD_BYTES: usize = 8;
/// Bytes in a kibibyte: Darwin reports the peak RSS in bytes, and it is converted to KiB.
const BYTES_PER_KIBIBYTE: i64 = 1024;
/// Return statuses encode the returning record's PC without colliding with the shared
/// entry's small stop, resume, or trap statuses.
const RETURN_STATUS_BASE: u32 = quench_bjit::call_record::GENERAL_RETURN_STATUS_BASE;
const _: () = assert!(MAX_NATIVE_RECORDS as u32 == quench_bjit::call_record::GENERAL_DISPATCH_BLOCKS);

const _: () = assert!(RETURN_STATUS_BASE > TERMINATED_STATUS as u32);
mod field_emit_arrays;
pub(crate) use field_emit_arrays::*;


mod field_emit_lanes;
use field_emit_lanes::*;


// projection survives an operation that can change storage or collect the object.
fn emit_js_cached_field_slot(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    receiver: ir::Value,
    site: u16,
    allow_holder: bool,
    fallback: ir::Block,
    binding: Option<FieldSlotBinding>,
    header: Option<object_slots::ObjectHeader>,
    packed_slot: Option<ir::Block>,
) -> (ir::Value, ir::Value) {
    use quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT as OBJECT;
    use quench_runtime::staged::machine::{Binary, Lane, Relation};
    use quench_runtime::staged::object::{extras_pointer, has_extras, inline_storage, object_record_at, plain_payload, proto_link, proto_object_record_id};
    use quench_runtime::staged::region::Region;
    use quench_runtime::vm::NATIVE_FIELD_CACHE_LAYOUT as CACHE;

    let base = receiver;
    let record_id = quench_runtime::staged::value::direct_object_id(&mut object_slots::emit(builder), base);

    let binding = binding.unwrap_or_else(|| emit_js_field_binding(builder, payload, site, fallback, None));
    let FieldSlotBinding { holder, receiver: receiver_shape, slot, records, arena, .. } = binding;
    let own = object_slots::emit(builder).raw_compare_imm(Relation::Equal, holder, i64::from(CACHE.own_holder));
    if !allow_holder {
        emit_js_guard(builder, own, fallback);
    }

    let object_slots::ObjectHeader { record, shape, inline, address: object, .. } = header
        .unwrap_or_else(|| object_slots::ObjectHeader::prove(builder, base, records, None, fallback));
    // The exact shape includes dictionary storage, which cannot match an own-data row.
    let same_shape = object_slots::emit(builder).raw_compare(Relation::Equal, shape, receiver_shape);
    emit_js_guard(builder, same_shape, fallback);
    // A holder read uses only the receiver's shape and prototype link. Its own
    // property representation is unrelated to the holder's slot address.
    let own_storage = |builder: &mut FunctionBuilder<'_>| {
        if let Some(packed_slot) = packed_slot {
            let packed = builder.create_block();
            let arena = builder.create_block();
            object_slots::emit(builder).branch_if(inline, (packed, &[]), (arena, &[]));
            builder.switch_to_block(packed);
            let mut stage = object_slots::emit(builder);
            let storage = stage.raw_load(Lane::I64, MemFlagsData::trusted(), object, OBJECT.payload_offset as i32);
            let plain = plain_payload(&mut stage, storage);
            stage.guard(plain, fallback);
            let slot = slot.read(stage.builder);
            let fits = stage.raw_compare_imm(Relation::UnsignedLess, slot, OBJECT.inline_property_count as i64);
            stage.guard(fits, fallback);
            let stride = stage.raw_const(Lane::I64, size_of::<u32>() as i64);
            let offset = stage.raw_binary(Binary::Mul, slot, stride);
            let address = record.offset_address(stage.builder, offset);
            let payload_offset = stage.raw_const(Lane::I64, OBJECT.payload_offset as i64);
            let address = stage.raw_binary(Binary::Add, address, payload_offset);
            stage.goto(packed_slot, &[address]);
            builder.seal_block(packed);
            builder.seal_block(arena);
            builder.switch_to_block(arena);
        }
        let mut stage = object_slots::emit(builder);
        if packed_slot.is_none() {
            let arena_storage = stage.raw_compare_imm(Relation::Equal, inline, 0);
            stage.guard(arena_storage, fallback);
        }
        // Plain storage has the arena start alone in the payload's lower half.
        let storage = stage.raw_load(Lane::I64, MemFlagsData::trusted(), object, OBJECT.payload_offset as i32);
        let half = stage.raw_const(Lane::I64, i64::from(u32::BITS));
        let upper = stage.raw_binary(Binary::ShiftRightUnsigned, storage, half);
        let plain = stage.raw_compare_imm(Relation::Equal, upper, 0);
        stage.guard(plain, fallback);
        storage
    };
    let address = if allow_holder {
        let own_block = builder.create_block();
        let holder_block = builder.create_block();
        let join = builder.create_block();
        builder.append_block_param(join, types::I64);
        object_slots::emit(builder).branch_if(own, (own_block, &[]), (holder_block, &[]));
        builder.switch_to_block(own_block);
        let storage = own_storage(builder);
        let address = arena.address(builder, storage, slot, fallback);
        object_slots::emit(builder).goto(join, &[address]);

        builder.switch_to_block(holder_block);
        let mut stage = object_slots::emit(builder);
        let link = proto_link(&mut stage, object);
        let id = proto_object_record_id(&mut stage, link, fallback).expect("an emitted guard continues");
        let prototype = object_record_at(&mut stage, records, id);
        let proto_shape = object_slots::exact_shape(stage.builder, MemFlagsData::trusted(), prototype);
        let same_holder = stage.raw_compare(Relation::Equal, proto_shape, holder);
        stage.guard(same_holder, fallback);
        let inline = inline_storage(&mut stage, prototype);
        let proto_storage = stage.raw_load(Lane::I64, MemFlagsData::trusted(), prototype, OBJECT.payload_offset as i32);
        let extras = has_extras(&mut stage, proto_storage);
        stage.guard(extras, fallback);
        let extras_pointer = extras_pointer(&mut stage, proto_storage);
        let present = stage.raw_compare_imm(Relation::NotEqual, extras_pointer, 0);
        stage.guard(present, fallback);
        let displaced = stage.builder.create_block();
        let in_arena = stage.builder.create_block();
        stage.branch_if(inline, (displaced, &[]), (in_arena, &[]));
        stage.builder.switch_to_block(displaced);
        let index = slot.read(stage.builder);
        let fits = stage.raw_compare_imm(Relation::UnsignedLess, index, OBJECT.inline_property_count as i64);
        stage.guard(fits, fallback);
        // Exact holder shape admits the data slot. Extras hold full Values;
        // keep this projection inside the same no-GC access as the live prototype.
        let stride = stage.raw_const(Lane::I64, OBJECT.property_value_size as i64);
        let offset = stage.raw_binary(Binary::Mul, index, stride);
        let address = stage.raw_binary(Binary::Add, extras_pointer, offset);
        let values_at = stage.raw_const(Lane::I64, OBJECT.extras_inline_values_offset as i64);
        let address = stage.raw_binary(Binary::Add, address, values_at);
        stage.goto(join, &[address]);
        stage.builder.switch_to_block(in_arena);
        let start = stage.load_u32(Region::Payload.mutable(), extras_pointer, OBJECT.extras_arena_start_offset as i32);
        let address = arena.address(stage.builder, start, slot, fallback);
        stage.goto(join, &[address]);
        builder.seal_block(own_block);
        builder.seal_block(holder_block);
        builder.seal_block(join);
        builder.switch_to_block(join);
        builder.block_params(join)[0]
    } else {
        let storage = own_storage(builder);
        arena.address(builder, storage, slot, fallback)
    };
    (address, record_id)
}

mod lane_helpers;
pub(crate) use lane_helpers::*;
pub use lane_helpers::{define_lane_helper_symbols, native_js_lane_helpers};

unsafe extern "C" fn interrupt_owner_in_lane(context: u64) -> u64 {
    // SAFETY: the running entry binds this owner for its whole native call.
    let context = unsafe { &*(context as *const CallContext) };
    u64::from(unsafe { context.interrupt_owner.as_ref() }.is_some_and(|owner| owner.exclusive_and_clear()))
}
mod lane_helper_facts;
pub(crate) use lane_helper_facts::*;


pub(crate) use quench_runtime::vm::engine_types::OwnConstant;
mod plan_facts;
pub(crate) use plan_facts::*;


#[quench_macros::ext(CompiledVm)]
impl Vm {
    pub(crate) fn vm_facts(&self) -> VmFacts<'static> {
        let html_dda = self.host.globals().iter().any(|global| global.capability == quench_runtime::host::CapabilityId::IsHTMLDDA);
        VmFacts { html_dda, diagnostics: self.programs.js_jit_diagnostics_enabled(), tiers: self.programs.tiers(), online: None, frozen: false,
            frozen_fields: None, frozen_constants: None, scalar: None, held_atoms: None, construct_plans: None, ahead: None, closed: None, proven_entry: false,
            this_trusted: self.this_trust.get() == 1 }
    }
}

/// `function_id` lowered as an ahead lane body (`Coverage::Prefix`, the lane body ABI) under
/// `helpers` and `facts`: it runs from the first record and leaves at the first instruction
/// it does not lower. `None` for the root and where nothing lowers.
fn lowered_lane_body(program: &ResidualProgram, function_id: u32, isa: &dyn cranelift_codegen::isa::TargetIsa,
    helpers: LaneHelpers, facts: VmFacts<'_>, global_reads: &quench_runtime::vm::global_facts::GlobalReads,
) -> Option<lane_region::LoweredRegion> {
    use quench_runtime::vm::specializer::Specializer;
    if function_id == 0 { return None; }
    let function = program.function_get(function_id as usize)?;
    let unit = lane_unit::with_budget(program, function_id, function, 0, &|_, _| Vec::new(),
        &|callee| program.function_get(callee as usize))?;
    let admitted = admission::ahead_unit(function_id)?;
    lane_region::RegionSpecializer { function_id, unit: &unit, helpers,
        fields: &[], global_reads, facts, generic: &[], admitted,
        direct: &std::collections::BTreeMap::new(), frame_captures: &[], isa,
        entry_fields: &lane_region::NO_ENTRY_FIELDS, number_reads: &[], int_entries: &[], number_entries: &[], string_entries: &[], typed_captures: &[], int_captures: &[], typed_kinds: &[],
        plan: lane_region::RegionPlan { entry_bounds: true, coverage: lane_region::Coverage::Prefix,
            completion: lane_region::Completion::Body, views: lane_region::ElementViews::Dense } }
        .specialize(program).ok().filter(|region| region.native != 0)
}

pub use quench_runtime::vm::engine_types::ExecutionMode;

/// Traps compiled code can raise, by status (index + 1); status 0 is a
/// normal return.
use quench_runtime::wasm::trap::COMPILED_TRAPS as TRAPS;

use quench_runtime::vm::engine_types::JIT_NATIVE_ENTRY_SAMPLE_INTERVAL;
use crate::compiled::tier_policy::{MAX_JIT_ROOT_FUNCTIONS, MAX_JIT_ROOT_BYTECODES_PER_FUNCTION, MAX_JIT_ROOT_CODE_BYTES, MAX_JIT_PROFILED_INDIRECT_TARGETS, THREAD_BUDGET, UNROLL_BUDGET, MAX_UNROLL_FACTOR, WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT, JS_TIER_LANE_ENTRY_RECORDS};

/// The status of a callout that raised: the VM's error (or panic) waits in
/// the context.
const RAISED_STATUS: i64 = TRAPS.len() as i64 + 1;
const TERMINATED_STATUS: i64 = quench_bjit::call_record::TERMINATED_STATUS as i64;
const _: () = assert!(TERMINATED_STATUS == RAISED_STATUS + 1, "the stencils' terminated status follows the raised one");

fn trap_status(trap: quench_runtime::WasmTrap) -> i64 {
    i64::from(trap.compiled_status().expect("compiled code raises only listed traps"))
}

/// Stack compiled code may use below its entry before a call traps as
/// exhausted; the interpreter's own guards bound the remainder.
const COMPILED_STACK_BUDGET: usize = 512 * 1024;

pub(crate) use quench_runtime::vm::engine_types::CallContext;

use quench_runtime::vm::engine_types::CallContextFields;

pub(crate) use quench_runtime::vm::engine_types::Raised;

use quench_runtime::vm::engine_types::ReferenceCallSiteCounts;

use quench_runtime::vm::engine_types::ReferenceCallTargetCounts;

pub(crate) use quench_runtime::vm::engine_types::ReferenceCallSiteDiagnostics;

use quench_runtime::vm::engine_types::WasmEntry;

pub(crate) use quench_runtime::vm::engine_types::NativeNumberResult;

pub(crate) use quench_runtime::vm::engine_types::CompiledFunction;

/// A Wasm program's compile (`compile_wasm_program`), the route `jit_routes` installs.
pub(crate) type WasmCompile = fn(&Vm, ProgramId, Value, bool, Option<usize>, bool, admission::CompiledUnit) -> Option<CompiledProgram>;
pub(crate) use quench_runtime::vm::engine_types::CompiledProgram;

use quench_runtime::vm::engine_types::WasmJitDiagnostics;

fn jit_diagnostics_enabled() -> bool {
    quench_runtime::trace::Channel::WasmJit.on()
}

mod program_counts;
pub use program_counts::*;

mod diagnostics;
use diagnostics::*;

/// Counts a lane-ABI region's run of `region` that ended in `run`, `lent` the payload, in the VM's tier events.
fn note_osr_run(events: &quench_runtime::vm::tier_events::TierEvents, run: &RegionRun, region: &LoopRegion, lent: bool) {
    use quench_runtime::vm::tier_events::Event;
    let inlined = !run.nested && matches!(run.exit, LaneExit::Inlined { .. });
    for (event, happened) in [(Event::OsrLent, lent), (Event::OsrExited, run.left(region)), (Event::OsrInlined, inlined)] {
        if happened { events.record(event); }
    }
}

pub(crate) use quench_runtime::vm::engine_types::CompiledOsrRegion;

pub(crate) use quench_runtime::vm::engine_types::EntryStamp;
mod osr_region_ext;
pub use osr_region_ext::*;


/// Analyze a loop candidate whose calls run inlined (`osr_loop::inline_region`), each
/// callee from `resolve` of the cached field its function is read from.
#[allow(clippy::too_many_arguments)]
pub(crate) fn analyze_inlining_osr_region<'a>(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[quench_runtime::value::Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: &quench_runtime::compile::liveness::RegisterMasks,
    header: u32,
    backedge: u32,
    resolve: &mut dyn FnMut(&[FieldUse], CalleeSource) -> Option<InlineCallee<'a>>,
) -> Option<LoopRegion> {
    osr_loop::inline_region(function, decoded, constants, sites, live, header, backedge, resolve)
}

/// Analyze a loop candidate through the shared region compiler's OSR mode.
/// Analyze a loop candidate and preserve the function PC that blocked admission.
pub(crate) fn analyze_osr_region_detailed(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[quench_runtime::value::Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    osr_loop::region(function, decoded, constants, sites, live, header, backedge, method_calls, native_call)
}

/// Whether the loop tier compiles regions under `policy`: `admission::may_compile` for a region.
pub(crate) fn loop_tier_compiles(policy: quench_runtime::MemoryPolicy) -> bool {
    admission::specialize(admission::UnitRequest { kind: admission::UnitKind::Region(policy), facts: Default::default() }).compiled().is_some()
}


mod lane_method_ext;
pub use lane_method_ext::*;


/// Eager publication has no code-cache admission budget: all requested bodies
/// must compile or the whole program fails. Owners release code and operands together.
use quench_runtime::vm::jit_backend::NativeCompileRejection;

/// Publication policy for relocation-free JIT entries. Compilation itself keeps
/// symbolic references for consumers that link functions before publication.
fn compile_native_function<T>(
    function: ir::Function,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    max_code_bytes: usize,
    publish: impl FnOnce(&[u8]) -> Option<T>,
) -> Result<T, NativeCompileRejection> {
    quench_runtime::vm::jit_backend::compile_function(function, isa, Some(max_code_bytes), |compiled, _| {
        if !compiled.buffer.relocs().is_empty() {
            return Err(NativeCompileRejection::Relocations);
        }
        publish(compiled.code_buffer()).ok_or(NativeCompileRejection::Publish)
    })
}

pub(crate) use quench_runtime::vm::engine_types::CompiledJsFunction;

pub(crate) use quench_runtime::vm::engine_types::JsNativeStep;

use quench_runtime::vm::engine_types::JsStepDispatch;

pub(crate) use quench_runtime::vm::engine_types::LaneMethod;

pub(crate) use quench_runtime::vm::engine_types::PublishedLaneMethod;

pub(crate) use quench_runtime::vm::engine_types::LaneExit;

/// The status of a lane body whose activation completes: its result word holds the value,
/// and `JsStepDispatch::returned_pc` the record that completes it (`LaneExit::Returned`). It
/// sits below the return statuses and above every small status.
/// The lane body's completion and exception statuses, defined once in `quench_bjit::call_record::LaneStatus`.
/// `Returned`: the activation completes, its result word holds the value and `JsStepDispatch::returned_pc`
/// names the completing record. `Threw`: the exception is in `Vm::lane_raised` and `returned_pc` names the
/// record that raised it (`LaneExit::Threw`), which native callers unwind through.
pub(crate) use quench_bjit::call_record::{LANE_BODY_RETURNED, LANE_BODY_THREW};

/// What a lane body's native call (`dispatch_fast::body_call_helper`) did: completed, with its
/// result in the call's register; missed before any effect, so the body leaves at the call;
/// or left the lane in the callee's activation it made.
/// Termination is terminal: the outer native body must not reconstruct or replay a call.
pub(crate) use quench_bjit::call_record::{
    LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_HOLDS, LANE_CALL_LEFT, LANE_CALL_MISSED, LANE_CALL_RAISED, LANE_CALL_TERMINATED,
};

mod lane_callouts;
pub(crate) use lane_callouts::*;

mod lane_bookkeeping;
pub use lane_bookkeeping::*;

mod lane_entry_state;
pub(crate) use lane_entry_state::*;


#[inline]
/// Whether a lane body runs on this thread now: its entry's words are the thread's lane frame's
/// (`LaneEntry::residual`), which another body's entry must keep (`Vm::run_nested_lane_method`).
pub(crate) fn body_running_in_lane() -> bool {
    let frame = frame_in_lane();
    // SAFETY: as `frame_in_lane`; the words are read and dropped here.
    unsafe { LaneEntry::of(&(*frame).dispatch) }.residual != 0
}

fn frame_in_lane() -> *mut BodyRunContext {
    let frame = LANE_FRAME.with(std::cell::UnsafeCell::get);
    // SAFETY: the frame is reached only through this pointer, on its thread, and no
    // reference into it outlives the statement that makes it.
    unsafe { (*frame).get_or_insert_with(BodyRunContext::new) as *mut BodyRunContext }
}

#[quench_macros::ext(JsStepDispatchOps1)]
impl JsStepDispatch {
    /// Construct and consume one owned activation in the entry's scope. The
    /// large dispatch does not cross an optional aggregate-return boundary.
    #[cfg(feature = "native-execution")]
    #[inline(always)]
    fn with<R>(vm: &mut Vm, program_id: ProgramId, frame: usize, start_pc: usize,
        allow_inline_calls: bool, views: bool, run: impl FnOnce(&mut Self, &mut Vm) -> R) -> Option<R> {
        let function = vm.frames[frame].function;
        Self::with_function(vm, program_id, (frame, function), start_pc, allow_inline_calls, views, run)
    }

    /// `with` for `function` of `program_id`, which runs above VM frame `frame`: a frameless
    /// activation's function is not its frame's, and may not be of the frame's program.
    /// The program is held as a local for the run: the payload borrows it (`residual`), and
    /// holding it keeps its record from unique-owner release while the dispatch runs. Reentrant
    /// entries own separate payloads, never a VM-local ID in TLS.
    #[inline(always)]
    fn with_function<R>(vm: &mut Vm, program_id: ProgramId, (frame, function): (usize, u32), start_pc: usize,
        allow_inline_calls: bool, views: bool, run: impl FnOnce(&mut Self, &mut Vm) -> R) -> Option<R> {
        let program = vm.programs.get(program_id)?;
        let body = program.function_get(function as usize)? as *const _;
        let vm_word = vm as *mut Vm as usize;
        let activation = &mut vm.frames[frame];
        let mut dispatch = JsStepDispatch {
            head: JsStepHead {
                native_locals: activation.locals.as_mut_ptr(),
                local_count: activation.locals.len(),
                vm: vm_word,
                residual: Rc::as_ptr(&program) as usize,
                ..JsStepDispatch::idle().head
            },
            program_id, frame, allow_inline_calls, start_pc,
            native_registers: activation.registers.as_mut_ptr(),
            register_count: activation.registers.len(),
            body,
            ..JsStepDispatch::idle()
        };
        // The prologue already coerced `this` (`Vm::call_this_value`); a frame that has not
        // initialized it leaves the receiver `DELETED`, at which a body's `LoadThis` leaves.
        let frame = &vm.frames[frame];
        let this = if frame.fixed_this { frame.this } else { Value::DELETED };
        // SAFETY: the activation's register file is live for this run, and its header is its own.
        unsafe { set_frame_word(dispatch.native_registers, CONTEXT_THIS, this.to_bits()) };
        if views { dispatch.refresh_heap_bases(vm, &program); }
        Some(run(&mut dispatch, vm))
    }

    /// The payload of no activation: no frame, registers, locals or VM, every base word unbound.
    fn idle() -> Self {
        Self {
            head: JsStepHead {
                loop_entry: 0,
                array_record_base: 0, collection_record_base: 0, string_record_base: 0, object_record_base: 0, function_record_base: 0,
                object_mark_blocks: 0, object_mark_block_count: 0, function_mark_blocks: 0, function_mark_block_count: 0,
                property_buffer: 0, field_entries: 0, native_locals: std::ptr::null_mut(), local_count: 0,
                epoch: 0, method_cache_atoms: 0, method_cache_atom_words: 0, stores_specialized: 0, store_watch: 0,
                empty_string: Value::DELETED.to_bits(),
                environment_storage: quench_runtime::tier_surface::absent_environment_storage(),
                array_mark_blocks: 0, array_mark_block_count: 0,
                typed_view_directory: 0, typed_view_pages: 0, buffer_relocations: 0,
                vm: 0, residual: 0, lane_context: 0, returned_pc: 0,
                lane_values_top: 0, lane_values_end: 0, lane_activations_top: 0, lane_frames_end: 0,
                object_cursor: 0, empty_object_layout: 0, empty_object_payload: 0, empty_object_proto: 0,
                array_cursor: 0, empty_array_layout: 0, empty_array_payload: 0, empty_array_proto: 0,
                ascii_unit_strings: 0,
                armed_array_proofs: quench_runtime::tier_surface::armed_proofs_address(),
                array_chain_index_free_address: quench_runtime::tier_surface::index_free_chain_link_address(),
                plain_depth: 0, plain_depth_limit: 0, body_table: 0, activation_count: 0, body_top: 0, native_table: 0,
                pop_observed_header: pop_observed_header_in_lane as *const () as usize,
            },
            program_id: ProgramId::MAIN, frame: usize::MAX, allow_inline_calls: false, start_pc: 0,
            #[cfg(feature = "native-execution")]
            stop_pc: JS_NO_STOP_PC,
            native_registers: std::ptr::null_mut(), register_count: 0,
            fixed_this_slot: std::ptr::null(),
            call_cache: 0, layout_seen: u64::MAX, bases_vm: 0, frameless: 0, call_targets: 0, proper_tail_calls: 0, element_get: 0,
            body: std::ptr::null(), inlined: 0, exit_line: 0,
            outcome: None,
        }
    }

    /// The VM stays in place throughout this entry. Derive the owner address
    /// from the same full-VM pointer as semantic callouts, without creating a
    /// shared borrow that later mutable callouts would invalidate. Rebind on
    /// every entry, including reuse of the thread-local lane frame by another VM.
    fn bind_native_storage(&mut self, vm: *mut Vm) {
        let offset = Vm::PROPERTY_BUFFER_OFFSET;
        self.property_buffer = vm.cast::<u8>().wrapping_add(offset) as usize;
        self.frameless = frameless::general_frameless_admit as *const () as usize;
        // SAFETY: the VM outlives this entry; the eval flags hold through it (`function_matches_in_lane`).
        let vm_ref = unsafe { &*vm };
        self.bind_run_storage(vm_ref);
        self.proper_tail_calls = u64::from(vm_ref.host.proper_tail_calls());
        self.element_get = general_elements::general_element_get as *const () as usize;
    }

    /// Object loads, stores and barriers share these bases in lane and general code.
    /// Allocation or collection between native entries may move any of them.
    /// The bases native code reads, as `vm` holds them now. They stand while this VM's record
    /// layout (`Heap::native_layout_epoch`: collections, record blocks, mark blocks), method
    /// cache atom words, typed view directory and slot tracking are as last read, and the
    /// lazily made empty string and unit strings exist: then one pass of compares replaces the
    /// rereads every allocating, call or step helper ends with.
    #[inline]
    fn refresh_object_bases(&mut self, vm: &Vm) {
        let layout = vm.heap_reads().native_layout_epoch();
        let atoms = vm.method_cache_atoms.words();
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        if self.bases_vm == (vm as *const Vm).addr() && self.layout_seen == layout
            && self.method_cache_atoms == atoms.as_ptr() as usize && self.method_cache_atom_words == atoms.len()
            && self.typed_view_directory == directory.addr() && self.typed_view_pages == pages
            && self.store_watch == vm.heap_reads().store_watch_word()
            && self.empty_string != Value::DELETED.to_bits() && self.ascii_unit_strings != 0
            && self.empty_object_proto == vm.realm_object_prototype(vm.realm.globals).to_bits()
            && self.empty_array_proto == vm.array_prototype_for_realm(vm.realm.globals).to_bits()
            && self.collection_record_base == vm.heap_reads().collection_record_base().map_or(0, |base| base as usize)
        {
            return;
        }
        self.reread_object_bases(vm);
        (self.layout_seen, self.bases_vm) = (layout, (vm as *const Vm).addr());
    }

    #[cold]
    #[inline(never)]
    fn reread_object_bases(&mut self, vm: &Vm) {
        // The empty object's template is dropped with the bases: the next empty allocation's helper
        // makes an object again, which captures the template anew (`capture_empty_object`).
        self.empty_object_proto = vm.realm_object_prototype(vm.realm.globals).to_bits();
        (self.empty_object_layout, self.empty_object_payload) = (0, 0);
        self.object_cursor = vm.heap_reads().native_object_cursor();
        // The empty array's template is dropped with the bases, as the object's is (`capture_empty_array`).
        self.empty_array_proto = vm.array_prototype_for_realm(vm.realm.globals).to_bits();
        (self.empty_array_layout, self.empty_array_payload) = (0, 0);
        self.array_cursor = vm.heap_reads().native_array_cursor();
        self.object_record_base = vm.heap_reads().object_record_base().map_or(0, |base| base as usize);
        self.function_record_base = vm.heap_reads().function_record_base().map_or(0, |base| base as usize);
        self.array_record_base = vm.heap_reads().array_record_base().map_or(0, |base| base as usize);
        self.collection_record_base = vm.heap_reads().collection_record_base().map_or(0, |base| base as usize);
        self.string_record_base = vm.heap_reads().string_record_base().map_or(0, |base| base as usize);
        self.ascii_unit_strings = vm.heap_reads().ascii_unit_strings_base().map_or(0, |base| base as usize);
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        (self.typed_view_directory, self.typed_view_pages) = (directory.addr(), pages);
        self.buffer_relocations = quench_runtime::tier_surface::buffer_relocations_address().addr();
        self.epoch = vm.heap_reads().collection_epoch();
        let (blocks, count) = vm.heap_reads().native_object_mark_blocks();
        (self.object_mark_blocks, self.object_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_function_mark_blocks();
        (self.function_mark_blocks, self.function_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_array_mark_blocks();
        (self.array_mark_blocks, self.array_mark_block_count) = (blocks as usize, count);
        self.empty_string = vm.empty_string_word().to_bits();
        self.store_watch = vm.heap_reads().store_watch_word();
        let atoms = vm.method_cache_atoms.words();
        (self.method_cache_atoms, self.method_cache_atom_words) = (atoms.as_ptr() as usize, atoms.len());
    }

    /// Records `object`, the empty object `Vm::object` just made for the current realm's prototype,
    /// as the template an inline empty allocation copies: its two record words and the prototype
    /// they were made for. The words depend on the prototype only (`Object::new`). Nothing is
    /// captured where allocation is profiled per record, which the inline path would skip.
    fn capture_empty_object(&mut self, vm: &Vm, object: Value) {
        if cfg!(any(feature = "profile-memory", feature = "profile-aggregate")) {
            return;
        }
        let Some(record) = vm.heap_reads().object_record(object) else { return };
        let (payload, layout) = record.stored_words();
        self.empty_object_proto = vm.realm_object_prototype(vm.realm.globals).to_bits();
        (self.empty_object_payload, self.empty_object_layout) = (payload, u64::from(layout));
    }

    /// Records `array`, the zero-length array `Vm::hole_array(0)` just made for the current realm's
    /// Array prototype, as the template an inline empty array allocation copies. Its elements are
    /// the static empty header, so the record's two words depend on the prototype only
    /// (`ArrayObject::fresh`), as an empty object's do. Not captured under per-record profiling.
    fn capture_empty_array(&mut self, vm: &Vm, array: Value) {
        if cfg!(any(feature = "profile-memory", feature = "profile-aggregate")) {
            return;
        }
        let Some(record) = vm.heap_reads().object(array) else { return };
        let (payload, layout) = record.stored_words();
        self.empty_array_proto = vm.array_prototype_for_realm(vm.realm.globals).to_bits();
        (self.empty_array_payload, self.empty_array_layout) = (payload, u64::from(layout));
    }

    /// Readies a region's parked dispatch (`CompiledOsrRegion::parked`) for a run of `program`
    /// above VM frame `frame`: the words `JsStepDispatch::with_function` and
    /// `bind_native_storage` bind, the run state the last run left reset to `idle`'s, and the
    /// bases refreshed (`refresh_heap_bases`), which reread only what moved since the last run.
    /// The words the run's binds set (`osr_lane`) are theirs.
    fn rebind_region(&mut self, vm: &mut Vm, program_id: ProgramId, program: &ResidualProgram, frame: usize, registers: *mut Value) {
        self.bind_lane_storage(std::ptr::from_mut(vm));
        (self.program_id, self.frame) = (program_id, frame);
        // The window the capture view reads and writes is the run's own, which the parked dispatch
        // last ran in only where the activation is the same; set before the bases are refreshed.
        self.native_registers = registers;
        self.reset_region_run();
        self.refresh_heap_bases(vm, program);
    }

    /// The run state a region's run leaves, reset to `idle`'s.
    #[inline(always)]
    fn reset_region_run(&mut self) {
        self.set_captures_word(0);
        (self.inlined, self.exit_line, self.returned_pc) = (0, 0, 0);
        (self.lane_values_top, self.lane_values_end, self.lane_activations_top, self.lane_frames_end) = (0, 0, 0, 0);
        self.environment_storage = quench_runtime::tier_surface::absent_environment_storage();
        self.outcome = None;
    }

    /// Readies a region's parked dispatch for another run of the activation it was last fully
    /// bound for (`EntryStamp`): its program, frame, register, local and body words, `this` slot
    /// and frame capture view stand (the run binds its captures itself, `osr_lane::bind_captures`).
    /// What the VM may have changed since is bound again: its run storage, the run state, the
    /// bases (a compare-only pass while nothing moved), the program's
    /// field entries (a moved cache table moves them) and the store specialization.
    #[inline]
    fn rewarm_region(&mut self, vm: &mut Vm, program_specialized: bool) {
        self.bind_run_storage(vm);
        self.reset_region_run();
        self.refresh_object_bases(vm);
        vm.frameless.bind(self);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.specialized && program_specialized);
    }

    /// Refresh the additional frame and array views read by native code.
    fn refresh_heap_bases(&mut self, vm: &Vm, program: &ResidualProgram) {
        self.refresh_object_bases(vm);
        self.fixed_this_slot = vm.frames.get(self.frame)
            .filter(|frame| frame.fixed_this)
            .map_or(std::ptr::null(), |frame| &frame.this as *const Value);
        self.refresh_capture_view(vm);
        vm.frameless.bind(self);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.specialized && program.specialized);
    }

    /// The window's captures word (`CONTEXT_BODY`): the frame's dense capture slots, which generated reads
    /// index (their address, count, and whether they admit every direct store), held in the window's header.
    fn captures_word(&self) -> u64 {
        // SAFETY: `native_registers` is the bound window, whose header is its own.
        unsafe { frame_word(self.native_registers, CONTEXT_BODY) }
    }

    fn set_captures_word(&self, word: u64) {
        // SAFETY: as `captures_word`; the dispatch owns the header of the window it runs in.
        unsafe { set_frame_word(self.native_registers, CONTEXT_BODY, word) }
    }

    /// The frame's dense capture slots, which generated reads index (the window's captures word): none
    /// while its slot memo is missing or stale, or its storage is not dense, and a read then
    /// leaves at its record.
    fn refresh_capture_view(&mut self, vm: &Vm) {
        let held = self.captures_word();
        let (values, len) = vm.frames.get(self.frame)
            .and_then(|_| vm.current_capture_slots(self.frame))
            .and_then(|(slots, root)| {
                if root.is_some() { return None; }
                // SAFETY: the frame's current memo owns these slots through this
                // collection epoch. Only dense, non-projected storage is admitted.
                unsafe { &*slots }.native_dense_view()
            })
            .unwrap_or((std::ptr::null(), 0));
        // The stores bit holds only while the slots are the ones it was admitted for.
        let stores = quench_bjit::shared_words::capture_stores(held) != 0 && values.addr() as u64 == quench_bjit::shared_words::capture_values(held);
        self.set_captures_word(entry_cell::capture_word(values, len, stores));
    }

    /// Binds the frame's capture slots once per activation. Only a lane entry makes the slot
    /// memo, so an AOT activation walks to its environment here (`Vm::cached_direct_capture`
    /// keeps the walk) and views the slots; later refreshes keep the view while the memo is
    /// current, and a collection that retires it leaves reads to the per-PC fallback.
    #[cfg(feature = "native-execution")]
    fn bind_captures(&mut self, vm: &mut Vm) {
        vm.cached_direct_capture(self.frame, 0, 0);
        self.refresh_capture_view(vm);
    }
}

#[cfg(feature = "native-execution")]
fn js_native_frame_storage_unchanged(frame: &Frame, dispatch: &JsStepDispatch) -> bool {
    frame.registers.len() == dispatch.register_count
        && frame.registers.as_ptr() == dispatch.native_registers
        && frame.locals.len() == dispatch.local_count
        && frame.locals.as_ptr() == dispatch.native_locals
}

#[cfg(feature = "native-execution")]
enum JsCalloutStep {
    Continue(usize),
    Stop(JsNativeStep),
}

/// Dynamic dispatch selects its opcode from the instruction, not a specialization.
#[cfg(feature = "native-execution")]
const DYNAMIC_JS_OPCODE: usize = meaning_compiled::OPCODE_COUNT;

#[cfg(feature = "native-execution")]
unsafe extern "C" fn js_step_callout(
    context: *mut CallContext,
    function: u64,
    arguments: *const u64,
    result: *mut u64,
) -> i64 {
    // SAFETY: the native entry owns the context and result storage.
    unsafe { js_semantic_callout::<false, DYNAMIC_JS_OPCODE>(context, function, arguments, result) }
}

use quench_runtime::vm::engine_types::StaticJsOperation;

pub use quench_runtime::vm::engine_types::NativeJsOperationEntry;

/// Resolve a compiler opcode identity to its derived semantic helper. The opcode
/// inventory generates this mapping; linked entries never dispatch an opcode.
#[cfg(feature = "native-execution")]
pub fn native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry> {
    Op::from_index(opcode).map(Op::native_semantic_entry)
}

pub(crate) fn native_js_operation_signature(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> Signature {
    let pointer = isa.pointer_type();
    call_signature::typed_signature(isa.default_call_conv(), &[pointer, types::I64, pointer, pointer], &[types::I64])
}

pub(crate) use quench_bjit::call_record::NATIVE_JS_STOPPED;
pub(crate) const NATIVE_JS_INVALID_PC: u32 = 2;
#[cfg(feature = "native-execution")]
const JS_NO_STOP_PC: usize = usize::MAX;

mod js_function_ext;
pub use js_function_ext::*;


#[cfg(test)]
thread_local! {
    /// The CLIF of each Wasm body this thread built, by function index, for tests of what the
    /// tier emits.
    static BUILT_BODIES: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Bind the activation's stable interrupt capability. The pointer is invariant;
/// the byte it addresses remains atomic and must be read at every safepoint.
fn native_interrupt_pointer(builder: &mut FunctionBuilder<'_>, context: ir::Value, fault_poll: bool) -> ir::Value {
    let offset = if fault_poll { std::mem::offset_of!(CallContext, head.poll_start) as i32 }
        else { CONTEXT_INTERRUPT };
    object_slots::emit(builder).raw_load(quench_runtime::staged::machine::Lane::I64, invariant(), context, offset)
}
mod region_core;
pub(crate) use region_core::*;


thread_local! {
    /// The context of the compiled call running on this thread, which a
    /// guard fault resumes from.
    static ACTIVE_CONTEXT: std::cell::Cell<*mut CallContext> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

mod guard_setup;
use guard_setup::*;
/// Runs numeric body `entry` on `arguments`, the window whose first slots are the call's
/// Values, under `interrupt`; the body proves each a Number once.
fn run_numeric_entry(
    entry: BodyEntry,
    arguments: *const u64,
    interrupt: &quench_runtime::ExecutionInterrupt,
    poll_page: Option<(usize, usize)>,
) -> BodyReturn {
    let flag = poll_page.map_or_else(
        || std::ptr::from_ref(interrupt.attention_flag()),
        |(start, _)| start as *const std::sync::atomic::AtomicBool,
    );
    let mut context = CallContext::native_adapter(std::ptr::null_mut(), flag, poll_page);
    context.interrupt_owner = interrupt;
    let descriptor = entry_protocol::EntryDescriptor { kind: entry_protocol::EntryKind::Numeric, receiver: 0, captures: 0, registers: arguments, entry };
    // SAFETY: the region reads only its parameter slots, which `arguments` holds for the
    // call, and its ABI does not inspect the adapter payload.
    let returned = unsafe { entry_protocol::enter(&mut context, &descriptor) };
    entry_protocol::numeric_result(&descriptor, returned)
}


/// Code alignment for each compiled function.
const FUNCTION_ALIGNMENT: usize = 64;

#[quench_macros::ext(CompiledVm4)]
impl Vm {
    pub(crate) fn set_execution_mode(&mut self, mode: ExecutionMode) {
        self.execution_mode = mode;
        self.lane_tiers_run = None;
        #[cfg(feature = "jit")]
        crate::regexp_native::enable(mode != ExecutionMode::Interpreted, (self.programs.tiers().regexp_stitch_runs(), self.programs.tiers().regexp_native_runs));
        self.set_narrow_runs(mode == ExecutionMode::Interpreted);
    }

    /// Lets hot functions reach lane bodies by the tier gate (`Runtime` runs for speed).
    pub(crate) fn enable_lane_methods(&mut self) { self.programs.enable_js_lane_methods(); }

    /// Whether the process enrolled the lane-body tier (a mode selection, not realm state).
    #[cfg(test)]
    pub(crate) fn methods_enrolled_in_lane(&self) -> bool { self.programs.js_jit_lane_methods_enabled() }

    pub(crate) fn native_execution_rejections(&self) -> u64 {
        self.native_execution_rejections
    }

    pub(crate) fn record_native_execution_rejection(&mut self) {
        self.native_execution_rejections = self.native_execution_rejections.saturating_add(1);
    }

    pub(crate) fn execution_mode(&self) -> ExecutionMode {
        self.execution_mode
    }

    /// A compiled tier's poll page is usable only when the shared entry can
    /// resume the protected-page fault back into the interpreter.
    pub(crate) fn compiled_poll_page(&self) -> Option<(usize, usize)> {
        native_poll_page(&self.execution_interrupt)
    }

    /// Whether any compiled tier may run (`tier_may_run` of every tier), decided once per execution
    /// mode and memory policy rather than at every lane entry.
    #[inline]
    pub(crate) fn tiers_run_in_lanes(&mut self) -> bool {
        match self.lane_tiers_run {
            Some(run) => run,
            None => *self.lane_tiers_run.insert(self.tier_may_run(crate::compiled::admission::Tier::ANY)),
        }
    }

    /// Whether any of `tiers` runs: compiled execution under a memory policy
    /// that compiles them (`PolicyTiers::js_function_tiers`) and a JIT mode that allows one, in a build whose profiles do not count
    /// interpreted work exactly.
    #[inline]
    pub(crate) fn tier_may_run(&self, tiers: &[crate::compiled::admission::Tier]) -> bool {
        !cfg!(quench_profiled)
            && self.execution_mode == ExecutionMode::Compiled
            && tier_policy::tier_may_run(self.memory_policy(), tiers)
    }

    /// Whether the entry paths claim `function`: a numeric candidate that pays for a native
    /// entry, or a body a lane body may take.
    pub(crate) fn js_tier_may_claim(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
    ) -> bool {
        // A function of a program with a loaded AOT image is claimed at its first entry, whatever its size and mode: its
        // image body is compiled already, so there is no compile to amortize, and an execution-only build has nothing else
        // to run it with.
        if self.images_run_in_lane() && self.programs.ahead_images(id, program).is_some() {
            return true;
        }
        // The Cranelift function tiers claim, and so do lane bodies, which `--b-jit` stitches from stencils (`UnitKind::Claim`).
        if admission::specialize(admission::UnitRequest { kind: admission::UnitKind::Claim, facts: admission::UnitFacts {
            cranelift_allowed: self.tier_may_run(crate::compiled::admission::Tier::CRANELIFT),
            base_lane_allowed: self.programs.js_jit_lane_methods_enabled() && self.tier_may_run(&[crate::compiled::admission::Tier::Base]),
            wasm_program: program.kind == quench_runtime::bytecode::ProgramKind::Wasm, ..Default::default() } }).compiled().is_none() {
            return false;
        }
        let Some(facts) = self.programs.js_entry_facts(id, function) else {
            return false;
        };
        let state = self.programs.js_tier(id, function);
        // Lane bodies claim only bodies that can amortize an entry (`amortizes_entry`): a claim
        // costs a short call-free one its leaf calls. A function the numeric tier cannot take
        // is still theirs to claim.
        let lane_claims = self.programs.js_jit_lane_methods_enabled()
            && program.function_get(function as usize).is_some_and(|body| body_may_amortize_in_lane(self.programs.tiers(), body));
        if quench_runtime::vm::tier_machine::js_tier_state(state.as_ref()) == quench_runtime::vm::tier_machine::TierState::Declined {
            return lane_claims;
        }
        let candidate = facts.candidate && program.function_get(function as usize).is_some_and(pays_native_entry);
        // Inlining may erase a short body's calls; a call-free candidate still has
        // to pay for native entry under the same cost policy.
        candidate || lane_claims
    }

    /// The JavaScript tier at the entry of a frameless lane activation of `function`, as
    /// `js_tier_frame_entry` is at a frame's: with the native result, the PC of the
    /// instruction the activation continues at, its register and the value to write there;
    /// else `None`, and the activation runs from its entry. `parameters` are the
    /// activation's parameter registers.
    pub(crate) fn js_tier_activation_entry(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        #[cfg(feature = "jit")]
        { self.js_tier_activation_entry_compiled(program, id, function, parameters) }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, id, function, parameters);
            None
        }
    }

    /// An execution-only build (no `jit`) compiles no function at an activation's entry.
    #[cfg(feature = "jit")]
    fn js_tier_activation_entry_compiled(
        &mut self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        // A compiled body that reads only its parameters runs as a direct call does
        // (`js_jit_compiled_call`); the activation completes at its `Return` with the result.
        if let Some(value) = self.js_jit_compiled_call(program, (id, function), false, parameters) {
            let body = program.function_get(function as usize)?;
            let last_pc = body.code.len().checked_sub(1)?;
            let terminal = body.code.get(last_pc)?.as_wide();
            if meaning_compiled::is_return(terminal) {
                return Some((last_pc, terminal.register_a(), value));
            }
        }
        let entry = TierEntry {
            program: id,
            function,
            parameters: parameters.iter().copied().collect(),
            facts: self.programs.js_entry_facts(id, function)?,
        };
        let entered = self.js_jit_at_entry(program, &entry);
        if entered.is_none() {
            self.programs.record_js_jit_fallback_entry(id, function);
        }
        entered
    }

    /// The callee's depth-0 capture under the same environment binding as the lane.
    pub(crate) fn environment_capture(&mut self, env: Value, slot: u16) -> Option<Value> {
        // A frameless activation's function has no environment of its own
        // (`load_capture_walk_miss`).
        let (slots, root) = self.walked_capture_slots(env, false, 0)?;
        // SAFETY: as `Vm::walked_capture_slots`; nothing collects before the read.
        self.owned_capture(unsafe { &*slots }, root, slot)
    }

    /// Runs the body a native caller's call pushed (`push_in_loop_call`) to its completion on
    /// the native stack, so the caller continues past the call natively instead of stopping
    /// for the loop to run the callee and entering again after it; a `call`'s returning from
    /// the caller's frame returns its value. A callee of another program, or one past the
    /// native stack budget, stays the loop's push.
    #[cfg(feature = "native-execution")]
    fn complete_pushed_call(&mut self, program: &ResidualProgram, caller: usize, call: WideInstruction,
        step: Result<quench_runtime::vm::StepResult, JsError>) -> Result<quench_runtime::vm::StepResult, JsError> {
        // A construction yields its receiver unless the body returns an object, as the loop's
        // return of a pushed constructor does (`CallCompletion::Constructor`).
        let (destination, call_guard, constructed) = match step {
            Ok(quench_runtime::vm::StepResult::PushFrame { destination, call_guard, completion: quench_runtime::vm::CallCompletion::Value }) =>
                (destination, call_guard, None),
            Ok(quench_runtime::vm::StepResult::PushFrame { destination, call_guard, completion: quench_runtime::vm::CallCompletion::Constructor(this) }) =>
                (destination, call_guard, Some(this)),
            step => return step,
        };
        let callee = self.frames.len() - 1;
        let stack = (self.frames[callee].program == self.frames[caller].program)
            .then(quench_runtime::stack::StackGuard::enter_optional).flatten();
        let Some(_stack) = stack else {
            let completion = constructed.map_or(quench_runtime::vm::CallCompletion::Value, quench_runtime::vm::CallCompletion::Constructor);
            return Ok(quench_runtime::vm::StepResult::PushFrame { destination, call_guard, completion });
        };
        let result = self.run_pushed_body(program, callee);
        // A construction yields the activation's own receiver, which a derived constructor's
        // `super()` binds in the body.
        let outcome = self.complete_user_frame(result, constructed.is_some());
        drop(call_guard);
        self.finish_pushed_call(caller, destination, call, outcome?)
    }

    /// Runs the pushed body in `callee`: a linked body that returns completes the call without a
    /// loop; any other transition it made is the loop's to continue, as its own entry of the
    /// body would.
    #[cfg(feature = "native-execution")]
    fn run_pushed_body(&mut self, program: &ResidualProgram, callee: usize) -> Result<quench_runtime::vm::FrameOutcome, JsError> {
        let caller_registers = self.active_registers;
        self.active_registers = self.frames[callee].registers.as_mut_ptr();
        let result = self.run_frame_general(program, callee);
        self.active_registers = caller_registers;
        result
    }

    /// The completed body's value as the pushing call's result: a construction yields the
    /// body's object or else its receiver; a `call` returning from the caller's frame returns
    /// it, any other writes the call's destination register.
    #[cfg(feature = "native-execution")]
    fn finish_pushed_call(&mut self, caller: usize, destination: Register, call: WideInstruction,
        outcome: quench_runtime::vm::FrameOutcome) -> Result<quench_runtime::vm::StepResult, JsError> {
        let outcome = match outcome {
            quench_runtime::vm::FrameOutcome::ConstructComplete { value, this } =>
                quench_runtime::vm::FrameOutcome::Complete(Value::from_bits(quench_runtime::staged::call_construct::concrete_construct_value(value.to_bits(), this.to_bits(), self.is_object_like(value)))),
            outcome => outcome,
        };
        match outcome {
            quench_runtime::vm::FrameOutcome::Complete(value) if call.returns_from_frame() => Ok(quench_runtime::vm::StepResult::Return(value)),
            quench_runtime::vm::FrameOutcome::Complete(value) => {
                self.frames[caller].registers[usize::from(destination)] = value;
                Ok(quench_runtime::vm::StepResult::Continue)
            }
            _ => Err(JsError::validation("an in-loop body completed without its value".into())),
        }
    }

    /// Entry obligations for a selected no-frame callee, before its first effect.
    #[inline(always)]
    fn enter_guarded_call(&self) -> Option<quench_runtime::stack::GuestCallGuard> {
        let guard = quench_runtime::stack::GuestCallGuard::enter().ok()?;
        (!self.execution_interrupt.atomic_flag().load(std::sync::atomic::Ordering::Relaxed)).then_some(guard)
    }

    /// The JavaScript tier at the entry of `frame`, an initialized frame at PC zero, made
    /// wherever a frame is entered: the general loop, and the lane's in-place frame calls
    /// (`frame_call_in_lane`). With the native result written to its return register, the PC
    /// of the `Return` that completes the frame; else `None`, the entry counted as an
    /// interpreter fallback, and the untouched frame runs from its entry.
    pub(crate) fn js_tier_frame_entry(&mut self, program: &ResidualProgram, frame: usize) -> Option<usize> {
        #[cfg(feature = "jit")]
        { self.js_tier_frame_entry_compiled(program, frame) }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, frame);
            None
        }
    }

    /// An execution-only build (no `jit`) compiles no function at an entry.
    #[cfg(feature = "jit")]
    fn js_tier_frame_entry_compiled(&mut self, program: &ResidualProgram, frame: usize) -> Option<usize> {
        if self.execution_mode != ExecutionMode::Compiled {
            return None;
        }
        if self.frames[frame].js_jit_skip_entry_once {
            self.frames[frame].js_jit_skip_entry_once = false;
            return None;
        }
        let function = self.frames[frame].function;
        let program_id = self.frames[frame].program;
        // Most entries are of functions no tier path can take.
        let facts = self.programs.js_entry_facts(program_id, function)?;
        let at_entry = self.frames[frame].pc == 0;
        if !facts.candidate && at_entry {
            self.programs.observe_unclaimed_entry(program, program_id, function, &self.frames[frame].registers);
        }
        let entry = self.frames.get(frame).filter(|_| facts.candidate && at_entry).and_then(|record| {
            let params = program.function_get(record.function as usize)?.params;
            Some(TierEntry {
                program: record.program,
                function: record.function,
                parameters: record.registers.iter().copied().take(usize::from(params)).collect(),
                facts: Rc::clone(&facts),
            })
        });
        let compiled_entry = entry.as_ref().and_then(|entry| self.js_jit_at_entry(program, entry));
        if let Some((return_pc, return_register, value)) = compiled_entry {
            // The frame's own register file: a lane frame call reaches here before
            // `active_registers` names the frame (`enter_script_frame_in_lane`).
            self.frames[frame].registers[usize::from(return_register)] = value;
            return Some(return_pc);
        }
        self.programs.record_js_jit_fallback_entry(program_id, function);
        if program.kind != quench_runtime::bytecode::ProgramKind::Wasm
            && self.programs.js_jit_diagnostics_enabled()
            && self.frames[frame].js_jit_interpreter_started.is_none()
        {
            self.frames[frame].js_jit_interpreter_started = Some(std::time::Instant::now());
        }
        None
    }

    /// Try the per-function JavaScript tier at an already-initialized frame's
    /// entry. A guard miss leaves the frame untouched so the interpreter can
    /// run from the same bytecode PC.
    pub(crate) fn js_jit_at_entry(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        // The Cranelift tiers' gate (`UnitKind::Entry`) comes before any entry is counted.
        let Some(unit) = admission::specialize(admission::UnitRequest { kind: admission::UnitKind::Entry,
            facts: admission::UnitFacts { cranelift_allowed: self.tier_may_run(crate::compiled::admission::Tier::CRANELIFT), ..Default::default() } }).compiled() else { return None };
        if program.kind == quench_runtime::bytecode::ProgramKind::Wasm {
            return None;
        }
        let (program_id, function_id) = (entry.program, entry.function);
        let function = program.function_get(function_id as usize)?;
        let facts = &*entry.facts;
        #[cfg(test)]
        if !self.programs.js_entry_specializations_enabled() { return None; }
        // Most entries are of functions no entry path can claim.
        if !facts.candidate {
            self.programs.observe_unclaimed_entry(program, program_id, function_id, &entry.parameters);
            return None;
        }
        let tier = self.programs.js_tier(program_id, function_id);
        if matches!(
            tier.as_ref(),
            Some(quench_runtime::vm::program_store::JsTierState::Unsupported | quench_runtime::vm::program_store::JsTierState::Rejected { .. })
        ) {
            self.programs.observe_unclaimed_entry(program, program_id, function_id, &entry.parameters);
            return None;
        }
        let params = usize::from(function.params);
        let arguments = entry.parameters.get(..params)?;
        let numeric = arguments.iter().all(|value| value.as_number().is_some());
        self.programs.record_js_jit_entry(program_id, function_id, numeric, function.params);
        let compiled = match tier {
            Some(quench_runtime::vm::program_store::JsTierState::Compiled(compiled)) => {
                if !numeric {
                    return None;
                }
                compiled
            }
            Some(
                quench_runtime::vm::program_store::JsTierState::Unsupported
                | quench_runtime::vm::program_store::JsTierState::Rejected { .. },
            ) => return None,
            Some(quench_runtime::vm::program_store::JsTierState::Hot { .. })
            | Some(quench_runtime::vm::program_store::JsTierState::PromotionPending)
            | None => {
                if !self.programs.note_js_function_entry(program_id, function_id, numeric, numeric) || !numeric {
                    return None;
                }
                self.js_tier_compile(unit, program_id, function_id)?
            }
        };
        if compiled.params() != params {
            return None;
        }
        self.programs.record_js_jit_native_entry(program_id, function_id);
        let poll_page = self.compiled_poll_page();
        let value = compiled.call(arguments, &self.execution_interrupt, poll_page)?;
        let last_pc = function.code.len().checked_sub(1)?;
        let terminal = function.code.get(last_pc)?.as_wide();
        (meaning_compiled::is_return(terminal)).then_some((last_pc, terminal.register_a(), value))
    }

    /// Compiles and installs `function`'s numeric body (`js_compiled::compile`); `None` where
    /// the specializer declines it or the tier does not install it.
    fn js_tier_compile(&mut self, unit: admission::CompiledUnit, program_id: ProgramId, function_id: u32) -> Option<Rc<CompiledJsFunction>> {
        if !cfg!(feature = "jit") {
            return None; // no run-time compile without the JIT: only image bodies run natively
        }
        let residual = self.programs.get(program_id)?;
        let compile_started = self.programs.js_jit_diagnostics_enabled().then(std::time::Instant::now);
        let key = (program_id, function_id);
        let pending = self.js_tier_pending.remove(&key).or_else(|| (!residual.function_get(function_id as usize).is_some_and(|function| base_body::kernel_loop(&function.instructions().collect::<Vec<_>>(), self.programs.constants(program_id), function, residual.register_root_masks(function_id), |recurrence| recurrence.closed_form()))).then(|| crate::js_compiled::start(&residual, function_id, unit)).flatten()); // a closed-form kernel loop costs less in the interpreter
        let image = match pending.map(|mut pending| (pending.poll(), pending)) {
            Some((std::task::Poll::Pending, pending)) => {
                self.js_tier_pending.insert(key, pending);
                return None;
            }
            Some((std::task::Poll::Ready(image), _)) => image.flatten(),
            None => None,
        };
        self.host.before_native_compilation();
        let peak_before = quench_runtime::trace::Channel::JitPeak.on().then(process_peak_rss_kib);
        let artifact = image.and_then(|image| image.load());
        if let Some(before) = peak_before {
            let after = process_peak_rss_kib();
            eprintln!(
                "QUENCH_JS_JIT_PEAK function={function_id} succeeded={} peak_before_kib={before} peak_after_kib={after}",
                artifact.is_some(),
            );
        }
        self.host.after_native_compilation();
        let artifact_failed = artifact.is_none();
        let compiled = artifact.and_then(CompiledJsFunction::from_artifact).map(Rc::new);
        let compile_rejection = Self::js_tier_compile_rejection(&residual, function_id, artifact_failed, compiled.is_none());
        let installed = self.programs.install_js_tier(program_id, function_id, compiled.clone());
        if let Some(compile_started) = compile_started {
            let rejection = if !installed && compiled.is_some() { Some("shared-code-cache-budget-exhausted") } else { compile_rejection };
            self.record_js_tier_compile(program_id, function_id, compile_started, compiled.as_deref().filter(|_| installed), rejection);
        }
        installed.then_some(())?;
        compiled
    }

    /// Why a compile installed nothing: the specializer declined the candidate
    /// (`artifact_failed`), or executable memory could not be allocated for its artifact.
    fn js_tier_compile_rejection(residual: &ResidualProgram, function_id: u32, artifact_failed: bool,
        unallocated: bool) -> Option<&'static str> {
        if artifact_failed {
            Some(crate::js_compiled::candidate_rejection_reason(residual, function_id))
        } else {
            unallocated.then_some("executable-memory-allocation-failed")
        }
    }

    /// Records a compile for the diagnostics: its time, the installed code's size, and why
    /// nothing was installed.
    fn record_js_tier_compile(&mut self, program_id: ProgramId, function_id: u32, started: std::time::Instant,
        installed: Option<&CompiledJsFunction>, rejection: Option<&'static str>) {
        self.programs.record_js_jit_compile(
            program_id,
            function_id,
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            installed.map_or(0, CompiledJsFunction::mapped_bytes),
            installed.is_some(),
            rejection,
        );
    }

    /// The JavaScript tier's direct entry of a plain call of a same-program user function,
    /// before any callee frame is pushed: the general loop's in-loop and known calls and the
    /// lane's frame calls (`frame_call_in_lane`) make it. Only an already-promoted function
    /// enters; its native subset is pure and has a guarded Number ABI. A call that returns
    /// its callee's completion (`returns`) completes its caller, so it and every guard miss
    /// stay on the ordinary frame path.
    pub(crate) fn js_jit_compiled_call(
        &mut self,
        program: &ResidualProgram,
        (program_id, function_id): (ProgramId, u32),
        returns: bool,
        arguments: &[Value],
    ) -> Option<Value> {
        if returns
            || !self.tier_may_run(crate::compiled::admission::Tier::ANY)
            || program_id != self.active_program
            || program.kind == quench_runtime::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        let (programs, interrupt) = (&mut self.programs, &self.execution_interrupt);
        let function = program.function_get(function_id as usize)?;
        let diagnostics = programs.js_jit_diagnostics_enabled();
        let native_result = {
            let compiled = match programs.js_tier_ref(program_id, function_id)? {
                quench_runtime::vm::program_store::JsTierState::Compiled(compiled) => compiled.as_ref(),
                _ => return None,
            };
            let params = usize::from(function.params);
            if compiled.params() != params {
                return None;
            }
            direct_call(compiled, arguments, interrupt)
        };
        if diagnostics {
            programs.record_js_jit_entry(program_id, function_id, true, function.params);
            programs.record_js_jit_native_entry(program_id, function_id);
        }
        native_result
    }

    /// The direct run of `function`'s compiled body a frameless activation keeps
    /// (`LaneView::tier_direct`): where its body reads only its parameters
    /// (`CompiledJsFunction::direct_callable`) and ends in a `Return`, which its result
    /// completes.
    pub(crate) fn direct_tier_entry(
        &self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
    ) -> Option<DirectTierEntry> {
        let quench_runtime::vm::program_store::JsTierState::Compiled(compiled) = self.programs.js_tier_ref(id, function)? else {
            return None;
        };
        let body = program.function_get(function as usize)?;
        let params = usize::from(body.params);
        (compiled.params() == params).then_some(())?;
        let return_pc = body.code.len().checked_sub(1)?;
        let terminal = body.code.get(return_pc)?.as_wide();
        (meaning_compiled::is_return(terminal)).then_some(())?;
        Some(DirectTierEntry {
            compiled: Rc::downgrade(compiled),
            return_pc,
            return_register: terminal.register_a(),
            function: (id, function),
            params: body.params,
        })
    }

    /// Runs `entry` on a frameless activation's `parameters`, as `js_jit_compiled_call` runs
    /// the body: the `Return` to continue at, its register and the result; `None` where an
    /// argument is no Number the body's guards admit, or the tier retired the artifact.
    pub(crate) fn run_direct_tier_entry(
        &mut self,
        entry: &DirectTierEntry,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        let compiled = entry.compiled.upgrade()?;
        let value = direct_call(&compiled, parameters, &self.execution_interrupt)?;
        let (program, function) = entry.function;
        self.programs.record_js_jit_entry(program, function, true, entry.params);
        self.programs.record_js_jit_native_entry(program, function);
        Some((entry.return_pc, entry.return_register, value))
    }

}
mod tier_entry_api;
pub use tier_entry_api::*;


#[cfg(test)]
#[path = "compiled_tests.rs"]
mod tests;

/// The lane body compile a core record holds type-erased (`LaneBody::Compiling`, `LoopBody::Compiling`).
#[inline]
pub(crate) fn pending_lane(pending: Box<dyn std::any::Any>) -> Box<PendingLaneMethod> {
    pending.downcast().unwrap_or_else(|_| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// `pending_lane`, borrowed.
#[inline]
pub(crate) fn pending_lane_ref(pending: &dyn std::any::Any) -> &PendingLaneMethod {
    pending.downcast_ref().unwrap_or_else(|| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// The loop region compile a core record holds type-erased (`LoopTier::pending`).
#[inline]
pub(crate) fn pending_osr(pending: Box<dyn std::any::Any>) -> Box<PendingOsrRegion> {
    pending.downcast().unwrap_or_else(|_| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}

/// `pending_osr`, borrowed.
#[inline]
pub(crate) fn pending_osr_ref(pending: &dyn std::any::Any) -> &PendingOsrRegion {
    pending.downcast_ref().unwrap_or_else(|| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}
