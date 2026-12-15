//! Name, environment and iteration access as staged rows: the environment local reads and
//! writes, the arguments length, the global-name store and `typeof`, and the iteration and
//! spread steps. Each is one definition every tier runs; what runs guest code or the host's
//! binding rules (the generic iterator protocol, a store's TDZ and constant checks) is a
//! host step the frame answers or declines (`HostStepFrame::global_name`, `local_step`, `protocol`).
use super::op_kind;
use super::{NumericFrame, NumericStage, Register, Step};

#[cfg(not(stencil_build))]
#[path = "names/decoders.rs"]
mod decoders;
#[path = "names/globals.rs"]
mod globals;
#[path = "names/locals.rs"]
mod locals;
mod routes;

#[cfg(not(stencil_build))]
pub(super) use decoders::decode;
pub(super) use routes::step_of;
#[cfg(not(stencil_build))]
pub use decoders::{GlobalLexicalAccess, global_lexical_access};
pub use globals::GlobalName;
pub use locals::LocalStep;

/// An iteration or spread step the host makes by the interpreter's own definition
/// (`Vm::call_out`): the protocol runs guest code (`@@iterator`, `next`, `return`), so a
/// frame answers it with a callout; and the test of a receiver's constant fields, whose
/// answer is VM state (a cache entry), which a frame answers the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    /// The iterator of the operand (`GetIterator`).
    GetIterator,
    /// The for-in state over the operand's key snapshot (`ForInStart`).
    ForInStart,
    /// Close the iterator in the operand (`IteratorClose`).
    IteratorClose,
    /// Append `length` holes to the array operand, then the optional element operand, spread
    /// where `spread` (`AppendArray`).
    AppendArray { length: usize, spread: bool },
    /// `rest.length` (`get` false, `RestLength`) or `rest[key]` (`RestGet`) of a rest view
    /// (`Function::rest_view`): the values the activation kept past its first `fixed`
    /// parameters while the rest register (`rest`, the second operand) holds `undefined`,
    /// else the array there. A key no kept value answers makes the rest array, into `rest`.
    RestView {
        get: bool,
        fixed: usize,
        rest: Register,
    },
    /// Whether the operand, a base class constructor's fresh receiver at the run of leading
    /// constant fields its body defines first, already holds that run as its defines would
    /// leave it (`ConstantFieldsHeld`): its exact shape is the one the run's first define,
    /// through cache site `site`, found already holding its name (`Vm::constant_fields_held`).
    /// It reads one cache entry and a shape, runs no guest code and raises nothing.
    ConstantFieldsHeld { site: u16 },
    #[cfg(not(stencil_build))]
    /// A literal, template, closure or object-construction step (`protocol_literals`).
    Literal(super::protocol_literals::LiteralStep),
    #[cfg(not(stencil_build))]
    /// A class, private-name or function-naming step (`protocol_classes`).
    Class(super::protocol_classes::ClassStep),
    #[cfg(not(stencil_build))]
    /// A by-name, environment, string or iteration-cleanup step (`protocol_values`).
    Value(super::protocol_values::ValueStep),
    #[cfg(not(stencil_build))]
    /// An activation-variable step: a local, a `var` binding, TDZ, an argument (`protocol_owned`).
    Owned(super::protocol_owned::OwnedVarStep),
    #[cfg(not(stencil_build))]
    /// A Wasm GC, reference, table, memory-init, atomic or exception step (`protocol_wasm`).
    Wasm(super::protocol_wasm::WasmHostStep),
}

impl Protocol {
    /// Whether the step is an activation variable's (`Owned`: a local, a `var` binding or a TDZ of the running
    /// activation), resolves or deletes a name through its scope (`ResolveName`, `DeleteName`: a `with` object or
    /// a direct eval's binding of a resumed generator's window), or makes a closure over its environment at its
    /// binding site: the owner of the running activation makes it (`LocalStep::names_activation`).
    #[cfg(not(stencil_build))]
    pub const fn names_activation(self) -> bool {
        use super::protocol_literals::LiteralStep;
        use super::protocol_values::ValueStep;
        matches!(
            self,
            Self::Owned(_)
                | Self::Value(ValueStep::ResolveName { .. } | ValueStep::DeleteName { .. })
                | Self::Literal(LiteralStep::Closure { .. })
        )
    }

    #[cfg(stencil_build)]
    pub const fn names_activation(self) -> bool {
        false
    }
}

#[cfg(not(stencil_build))]
/// The bits of a `CloneEnv`'s immediate that name its clone plan: an environment window's record
/// (`dispatch_fast::specialize_environment_window`) carries its register count above them.
pub(crate) const ENVIRONMENT_CLONE_PLAN_MASK: u32 = u16::MAX as u32;

/// The kinds the routes of `step_of` run: every name, environment and iteration row but the
/// delegated ones.
const ROUTED_KINDS: &[u16] = &[
    op_kind::LOAD_ENV_LOCAL,
    op_kind::STORE_ENV_LOCAL,
    op_kind::ARGUMENTS_LENGTH,
    op_kind::ARGUMENT_GET,
    op_kind::GLOBAL_TYPEOF,
    op_kind::SET_FUNCTION_NAME,
    op_kind::GLOBAL_WRITE,
    op_kind::GLOBAL_LEXICAL_LOAD,
    op_kind::GLOBAL_LEXICAL_STORE,
    op_kind::LOAD_NAME,
    op_kind::PROTOCOL,
    op_kind::FOR_IN_NEXT,
    op_kind::ENUMERATED_GET,
    op_kind::CLONE_ENV,
    op_kind::ITERATOR_CLEANUP_PUSH,
    op_kind::ITERATOR_CLEANUP_POP,
];

/// The kinds of the spread and super calls, and of the captures, which `delegated_step_of` routes.
const SPREAD_KINDS: &[u16] = &[op_kind::SPREAD_CALL, op_kind::SUPER_CALL];
const CAPTURE_KINDS: &[u16] = &[op_kind::LOAD_CAPTURE, op_kind::STORE_CAPTURE];

/// Asserts that a dispatcher instantiated for `KIND` admits the operation `OP`; elsewhere the arm is
/// unreachable. The arm runs in place after it, no closure taking the frame's address.
#[inline(always)]
fn admitted<const KIND: u16, const OP: u16>() {
    if !const { op_kind::admits(KIND, &[OP]) } {
        unreachable!()
    }
}

/// Define `destination` with a callout's word and fact.
#[inline(always)]
fn defined<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    read: Option<(S::Word, F::Fact)>,
) -> Step<S::Word, F::Control> {
    match read {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

#[cfg(test)]
mod tests;
