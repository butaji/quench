//! The imports the base-region tests share. Each test file imports them with one glob of this module,
//! mounted by `quench-runtime-engine`'s `compiled_unit_tests` beside the tests that use it.

pub(crate) use crate::compiled_ext_traits::*;
pub(crate) use quench_emit::codegen::ir::{self, types};
pub(crate) use quench_emit::{Builder, FunctionBuilderContext, Variable};
pub(crate) use std::rc::Rc;
pub(crate) use std::sync::Mutex;
pub(crate) use std::collections::BTreeMap;
pub(crate) use crate::compiled::LaneHelpers;
pub(crate) use crate::compiled::{ElementViews, NativeFieldLoad};
pub(crate) use crate::compiled::base_rows::{self, Heap, HeapRow};
pub(crate) use crate::compiled::lane_interface::OperandKinds;
pub(crate) use crate::compiled::lane_unit::{InlinedCall, Origin};
pub(crate) use crate::compiled::osr_loop::LoopRegion;
pub(crate) use crate::compiled::base_region::*;
pub(crate) use crate::compiled::base_region::decode::*;
pub(crate) use crate::compiled::base_region::entry_facts::*;
pub(crate) use crate::compiled::base_region::function::inlined_exit_key;
pub(crate) use crate::compiled::base_region::globals::*;
pub(crate) use crate::compiled::base_region::link::SymbolSite;
pub(crate) use crate::compiled::base_region::link::row_entries;
pub(crate) use crate::compiled::base_region::link::*;
pub(crate) use crate::compiled::base_region::plan::*;
pub(crate) use crate::compiled::base_region::repr::*;
pub(crate) use crate::compiled::base_region::resume::ResumeTable;
pub(crate) use crate::compiled::base_region::resume::*;
pub(crate) use crate::compiled::base_region::sites::*;
pub(crate) use crate::compiled::base_region::span::*;
pub(crate) use crate::compiled::base_region::steps::covers;
pub(crate) use crate::compiled::base_region::steps::*;
pub(crate) use crate::compiled::base_region::stitch::*;
pub(crate) use crate::compiled::base_region::webs::*;
pub(crate) use oxc_ast::ast::{BinaryOperator, UnaryOperator};
pub(crate) use quench_bjit::numeric::{self, Kind, Place};
pub(crate) use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
pub(crate) use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, OperandKind, Register, ResidualProgram, WideInstruction,
};
pub(crate) use quench_runtime::code_dependencies::InstanceofFact;
pub(crate) use quench_runtime::typed_ir::{Rep, Type};
pub(crate) use quench_runtime::value::Value;
pub(crate) use quench_runtime::vm::in_presence::InPresence;
