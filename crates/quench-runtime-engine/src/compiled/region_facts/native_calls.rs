//! Calls of natives a body knows by identity: the callee register was defined by a field read
//! of a Stable global whose member was a native function when the body was compiled
//! (`GlobalRead::NativeMember`). The call guards that identity, a fact that may vary per
//! execution, and runs the native's operation inline; any other callee or operand takes the
//! call's helper.
//!
//! A method of a string or an array is known the same way: the callee register was defined by
//! a field read the VM resolved to the realm's native method (`Vm::method_native`), and the call
//! guards the callee's identity at run time, as the receiver varies per execution.
//!
//! A Math operation is SSA code on the call's operands: arguments read as unboxed Numbers (each
//! proved once, leaving at the call where one is not a Number), the result defined as a
//! Float64 (or Int32) register. Nothing is written back, boxed or reloaded: the operation runs
//! no guest code and allocates nothing. A builtin of strings, arrays and `Number.isInteger`
//! (`builtin_calls`) runs its staged row, its result a tagged Boolean, Number or string, or an
//! int32.

use super::builtin_calls::Builtin;
use super::data_view_calls::DataViewCall;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::tier_surface::Native;
use quench_runtime::vm::global_facts::scalar_native;
use quench_runtime::vm::number::math_call;

/// A native a call runs inline: a Math function of Numbers that native code lowers
/// (`MathCall::is_row`), computed by its staged row; or a builtin on its staged row (`Builtin`).
#[derive(Clone, Copy)]
pub(crate) enum Inline {
    Math(MathCall),
    Builtin(Builtin),
    /// A scalar native (`global_facts::scalar_native`), called in place by its helper (`Lowering::scalar_native_call`).
    Scalar,
    /// A DataView getter or setter of a fixed-width element, run on the view's bytes (`data_view_calls`).
    DataView(DataViewCall),
    /// Any other native whose in-place body a loop may call and go on (`dispatch_fast::in_place_in_loop`):
    /// called by the scalar natives' helper with the call's receiver (`Lowering::scalar_native_call`).
    InPlace,
    /// A collection lookup (`LOOKUPS`): the lookup alone on the receiver and key, by the native its callee is
    /// (`lane_allocations::collection_lookup_in_lane`).
    Lookup,
}

/// The collection lookups a call runs as a lookup alone (`Inline::Lookup`): each reads its receiver's entries
/// and allocates nothing (`Vm::pure_collection_lookup`).
pub(crate) const LOOKUPS: [Native; 6] = [
    Native::MapGet,
    Native::MapHas,
    Native::SetHas,
    Native::WeakMapGet,
    Native::WeakMapHas,
    Native::WeakSetHas,
];

/// The argument count of a scalar native's binary form, and of the scalar call that takes two.
const BINARY_ARGUMENTS: u16 = 2;

/// The bit of the scalar natives' helper's count that marks an in-place native's call (`Inline::InPlace`).
pub(crate) const IN_PLACE_CALL: u64 = 1 << 32;

impl Inline {
    /// The operation `native` runs inline, if any: the Math row `number::math_call` derives for
    /// native code, else a builtin's row.
    fn of(native: Native) -> Option<Self> {
        math_call(native)
            .filter(|call| call.is_row())
            .map(Self::Math)
            .or_else(|| Builtin::of(native).map(Self::Builtin))
            .or_else(|| scalar_native(native).then_some(Self::Scalar))
            .or_else(|| DataViewCall::of(native).map(Self::DataView))
            .or_else(|| LOOKUPS.contains(&native).then_some(Self::Lookup))
            .or_else(|| crate::dispatch_fast::in_place_in_loop(native).then_some(Self::InPlace))
    }

    /// The arguments the inline operation reads; a call passing another count takes the native.
    const fn arguments(self) -> u16 {
        match self {
            Self::Lookup => 1,
            Self::Scalar | Self::InPlace => BINARY_ARGUMENTS,
            Self::Math(call) => call.arity(),
            Self::Builtin(builtin) => builtin.arguments(),
            Self::DataView(call) => call.required(),
        }
    }

    /// Whether a call passing `count` arguments runs the operation inline: a scalar native takes one or two (`parseInt(s)`,
    /// `parseInt(s, 10)`), every other operation exactly `arguments`.
    const fn accepts(self, count: u16) -> bool {
        match self {
            Self::Scalar => count == 1 || count == BINARY_ARGUMENTS,
            Self::InPlace => count <= BINARY_ARGUMENTS,
            Self::DataView(call) => call.accepts(count),
            _ => count == self.arguments(),
        }
    }
}

/// Whether a lane body runs a call of `native` inline, which a loop holds natively (`holds_in_loop`). A loop whose calls are all such runs
/// natively in a body (`loop_body::offer_body`).
pub(crate) fn inlines_in_loop(native: Native) -> bool {
    Inline::of(native).is_some()
}

/// Whether a call of `native` with `count` arguments runs inline in a loop that holds it, the lane's test
/// of `intrinsic_calls` (`accepts`) for the region analysis.
pub(crate) fn inlines_in_loop_call(native: Native, count: u16) -> bool {
    Inline::of(native).is_some_and(|inline| inline.accepts(count))
}

/// Whether the call at `pc` of `decoded` is a method call of a native that `inlines_in_loop_call` runs in place:
/// its callee is the register a field read of the realm's native method defined last before it (as
/// `intrinsic_calls` finds it), which `Vm::method_native` answers.
pub(crate) fn native_method_call(machine: &mut Vm, decoded: &[WideInstruction], pc: usize) -> bool {
    let call = decoded[pc];
    if !quench_runtime::staged::meaning::means(call, quench_runtime::staged::meaning::Meaning::Call)
    {
        return false;
    }
    let callee = call.register_b();
    let Some(definition) = (0..pc).rev().find(|at| {
        decoded[*at]
            .written_registers()
            .any(|register| register == callee)
    }) else {
        return false;
    };
    let Some(quench_runtime::vm::global_facts::GlobalRead::NativeMember { native, .. }) =
        machine.method_native(&decoded[definition])
    else {
        return false;
    };
    inlines_in_loop_call(
        native,
        quench_runtime::bytecode::ImmediateLayout::argument_count(call.imm()),
    )
}
