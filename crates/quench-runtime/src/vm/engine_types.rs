//! The types the VM core holds for its engine layer (`quench-runtime-engine`: lane handlers
//! and compiled tiers), one file per subsystem. Their behaviour stays in the engine, as
//! extension traits on them.
#![allow(unused_imports)]
use super::*;
use crate::bytecode::InstructionField;
use std::cell::{RefCell, UnsafeCell};
use std::ops::{Deref, DerefMut};
use smallvec::SmallVec;
use crate::bytecode::Function;
use crate::staged::frame::{CONTEXT_THIS, CONTEXT_ENV};
use super::lane_values::HEAP_WINDOW;
use super::tier_machine::{TierEvent, TierState};
use quench_bjit::shared_words::KIND_NATIVE;
use crate::heap::PlainPropertyStorage;
use super::activation::JobRoot;
use super::caller_view::CallerView;
use super::activation::frame_record::extend_this_env_roots;
use super::engine_calls::names_dead_callee;
use super::error::stack_capture::FrameSite;
use crate::staged::frame::{CONTEXT_PACKED, CONTEXT_CALLEE, CONTEXT_CALL, CONTEXT_CALLER_REGISTERS, CONTEXT_CALLER_BASE};
use quench_bjit::call_record::LANE_BODY_NOT_ENTERED;
use crate::folded_roots::{FoldedRoots, RootedCode};
use super::jit_backend::relocatable_code::RelocatableCode;
use crate::bytecode::{NESTED_ARGUMENTS, NESTED_CHAIN};
use crate::staged::plan_fields::FieldClass;
use crate::heap::InlineObjectHeader;
use crate::staged::wasm_instance::Storage;
use crate::staged::record_heads::CallContextHead;
use crate::heap::TableWords;
use super::dispatch_frame::PendingGeneralCall;
use crate::typed_ir::Type;
use crate::wasm::simd::SimdKernel;
use crate::code_dependencies::Invalidation;
use crate::staged::js_step_head::JsStepHead;
use quench_bjit::call_record::CallRecord;
use super::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
use crate::wasm::integer::I32BinaryOperator;
use super::lane_values::LaneValues;
use super::lane_activations::LaneActivations;
use super::activation::FrameRecord;

use crate::compile::aot_facts::AotFacts;
use super::tier_policy::Tiers;

pub use super::fact_edge::{ExitFact, FactMissing};

mod activations;
pub use activations::*;
mod ahead_images;
pub use ahead_images::*;
mod call_contexts;
pub use call_contexts::*;
// Named here too: the core's own `CallContext` and `CallTarget` would otherwise meet these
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
mod inlining;
pub use inlining::*;
mod lane_frames;
pub use lane_frames::*;
mod lane_instructions;
pub use lane_instructions::*;
mod lane_methods;
pub use lane_methods::*;
mod lane_stack;
pub use lane_stack::*;
mod lane_views;
pub use lane_views::*;
mod loop_regions;
pub use loop_regions::*;
mod osr;
pub use osr::*;
mod region_analysis;
pub use region_analysis::*;
mod script_targets;
pub use script_targets::*;
pub use script_targets::CallTarget;
mod wasm_instances;
pub use wasm_instances::*;
