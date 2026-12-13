use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use quench_runtime::bytecode::Function;
use quench_runtime::bytecode::{FieldLookup, ImmediateLayout, Register, WideInstruction};
use quench_runtime::staged::{
    CallEntry, CalleeKind, DirectPlan, Identity, Operation, Resolved, plan_entry,
};
use quench_runtime::typed_ir::BindingTime;
use quench_runtime::value::Value;
use crate::compiled::admission::admit_callee;
use crate::compiled::lane_unit::admission::{InlineScope, inlinable};
use crate::compiled::lane_unit::admission::{inline_recovery, returns_or_keeps};
use quench_runtime::vm::engine_types::CalleeBinding;
use quench_runtime::vm::engine_types::CallRecovery;
use quench_runtime::vm::engine_types::CallTarget;
use quench_runtime::vm::engine_types::InlinedCall;
use crate::compiled::tier_policy::MAX_UNIT_INLINED_INSTRUCTIONS;
use crate::compiled::lane_unit::emit::unit;

use crate::compiled::lane_unit::*;
use quench_runtime::bytecode::Class;
#[path = "tests/liveness_and_bindings.rs"]
mod liveness_and_bindings;
