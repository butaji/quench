//! The imports the `Emit` tests share. Each test file imports them with one glob of this module,
//! mounted by `quench-runtime-engine`'s `compiled_unit_tests` beside the tests that use it.

pub(crate) use crate::compiled::prelude::*;
pub(crate) use crate::compiled::object_slots::*;
pub(crate) use crate::compiled::object_slots::emit::*;
pub(crate) use crate::compiled::object_slots::emit::Emit;
pub(crate) use quench_emit::regions;
pub(crate) use quench_emit::codegen::ir::AbiParam;
pub(crate) use quench_emit::codegen::ir::InstBuilder;
pub(crate) use quench_runtime::bytecode::Register;
pub(crate) use quench_runtime::staged::flow::FlowStage;
pub(crate) use quench_runtime::staged::emitted_words;
pub(crate) use quench_runtime::staged::machine::{
    Binary, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Unary,
};
pub(crate) use quench_runtime::staged::math::FloatUnary;
pub(crate) use quench_runtime::staged::number_machine as numbers;
pub(crate) use quench_runtime::staged::region::Mutability;
pub(crate) use quench_runtime::staged::{Access, Domain, NumericStage, Stage, Table};
pub(crate) use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
pub(crate) use quench_runtime::tier_surface::PlainPropertyStorage;
pub(crate) use quench_runtime::vm::engine_types::NativeFieldLoad;
pub(crate) use quench_runtime::vm::engine_types::InheritedConstant;
