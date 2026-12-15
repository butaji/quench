//! The types the VM core holds for its engine layer (`quench-runtime-engine`: lane handlers
//! and compiled tiers), one file per subsystem. Their behaviour stays in the engine, as
//! extension traits on them.
#![allow(unused_imports)]
use super::activation::FrameRecord;
use super::activation::JobRoot;
use super::activation::frame_record::extend_this_env_roots;
use super::caller_view::{CallerFields, CallerView};
use super::dispatch_frame::PendingGeneralCall;
use super::engine_calls::names_dead_callee;
use super::error::stack_capture::FrameSite;
use super::native_code::relocatable_code::RelocatableCode;
use super::lane_activations::LaneActivations;
use super::lane_values::HEAP_WINDOW;
use super::lane_values::LaneValues;
use super::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
use super::*;
use crate::bytecode::Function;
use crate::bytecode::InstructionField;
use crate::bytecode::{NESTED_ARGUMENTS, NESTED_CHAIN};
use crate::code_dependencies::Invalidation;
use crate::folded_roots::{FoldedRoots, RootedCode};
use crate::heap::InlineObjectHeader;
use crate::heap::PlainPropertyStorage;
use crate::heap::TableWords;
use crate::staged::frame::KIND_NATIVE;
use crate::staged::frame::{
    CONTEXT_CALL, CONTEXT_CALLEE, CONTEXT_CALLER_BASE, CONTEXT_CALLER_REGISTERS, CONTEXT_PACKED,
};
use crate::staged::frame::{CONTEXT_ENV, CONTEXT_THIS};
use crate::staged::js_step_head::JsStepHead;
use crate::staged::plan_fields::FieldClass;
use crate::staged::record_heads::CallContextHead;
use crate::staged::wasm_instance::Storage;
use crate::typed_ir::Type;
use crate::wasm::integer::I32BinaryOperator;
use crate::wasm::simd::SimdKernel;
use quench_facts::call_record::CallRecord;
use quench_facts::call_record::LANE_BODY_NOT_ENTERED;
use smallvec::SmallVec;
use std::cell::{RefCell, UnsafeCell};
use std::ops::{Deref, DerefMut};

use super::tier_policy::Tiers;
use crate::compile::aot_facts::AotFacts;

pub use super::fact_edge::{ExitFact, FactMissing};

mod activations;
pub use activations::*;
mod ahead_images;
pub use ahead_images::*;
mod call_contexts;
pub use call_contexts::*;
// Named here too: the core's own `CallOrigin` and `CallTarget` would otherwise meet these
// in two glob imports.
pub use call_contexts::CallContext;
mod callbacks;
pub use callbacks::*;
mod compiled_programs;
pub use compiled_programs::*;
mod construct_plans;
pub use construct_plans::*;
mod direct_calls;
pub use direct_calls::*;
mod execution;
pub use execution::*;
pub mod frame_handle;
pub mod frame_lens;
pub use frame_lens::{FrameFacts, FrameMap, Home};
mod inlining;
pub use inlining::*;
mod lane_frames;
pub use lane_frames::*;
mod completion;
pub use completion::*;
mod lane_instructions;
pub use lane_instructions::*;
mod lane_rows;
mod row_images;
pub use row_images::{LeafRow, OPERANDS_NOTED, operand_class};
pub use lane_rows::*;
mod lane_methods;
pub use lane_methods::*;
mod lane_stack;
pub use lane_stack::*;
mod lane_views;
pub use lane_views::*;
mod keyed_bodies;
pub use keyed_bodies::*;
mod loop_regions;
pub use loop_regions::*;
mod osr;
pub use osr::*;
mod region_analysis;
pub use region_analysis::*;
mod script_targets;
pub use script_targets::CallTarget;
pub use script_targets::*;
mod wasm_instances;
pub use wasm_instances::*;
