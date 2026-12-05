//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).

use super::builtins;
use super::heap;
use super::kinds;
use super::kinds::{
    Argc, Bound, Context, INT32, Intrinsic, Out, Piece, RANK_INT32, Val, constant, operand,
    register,
};
use super::lower;
use super::paths;
use super::reals;
use super::stdin_lines;
use super::trails::{self, LeTable};
use super::union;
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_layers::engine::closed::Absence;
use quench_runtime::bytecode::{ImmediateRole, Operand, OperandKind, Traits, WideInstruction};
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_binary_opcode, is_get_field_opcode,
    is_get_index_opcode, is_inc_dec_opcode, is_load_const_opcode, is_load_this_opcode,
    is_move_opcode, is_unary_opcode,
};
use quench_runtime::staged::{
    Allocation, Domain, NegativeZero, NumberOperation, Overflow, numeric,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::math_function_rows;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise};
use std::borrow::Cow;
use std::sync::LazyLock;

#[path = "ops/arithmetic.rs"]
mod arithmetic;
#[path = "ops/branch.rs"]
mod branch;
#[path = "ops/calls.rs"]
mod calls;
#[path = "ops/elements.rs"]
mod elements;
#[path = "ops/fields.rs"]
mod fields;
#[path = "ops/globals.rs"]
mod globals;
#[path = "ops/homes.rs"]
mod homes;
#[path = "ops/math.rs"]
mod math;
#[path = "ops/methods.rs"]
mod methods;
#[path = "ops/operators.rs"]
mod operators;
#[path = "ops/prefix.rs"]
mod prefix;
#[path = "ops/values.rs"]
mod values;

pub(super) use arithmetic::number;
pub(super) use branch::{bounded, relation, set_narrowed};
pub(super) use calls::{call, forwarding_call, printable, reads_this};
pub(super) use elements::{masked, masked_within, static_index};
pub(super) use globals::{FROZEN_NUMBERS, INTRINSICS, host_name};
pub(super) use homes::{holder, loaded_local};
pub(super) use math::{MATH_CONSTANTS, NUMBER_METHODS, math_edge, math_intrinsic, value_of};
pub(super) use operators::{
    absence, comparison, constant_number, decided_comparison, null_relation, numeric_pair,
};
pub(super) use values::value;
