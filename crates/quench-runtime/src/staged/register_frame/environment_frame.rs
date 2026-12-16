//! The environment part of a register frame: its environment slots, `arguments` binding and
//! the window activation's scope chain.

use crate::bytecode::Atom;
use super::{Frame, Stage};
use crate::bytecode::Register;

/// A frame's reading of the activation's environment, `arguments` binding and scope chain; a frame
/// that holds none of them declines each, leaving the row to its miss.
pub trait EnvironmentFrame<S: Stage>: Frame<S> {
    /// The activation's environment storage word that holds its `slot`, and the fact its slot reads
    /// carry (`environment::environment_slot`); `None` where the frame holds no environment that
    /// binds the slot itself.
    #[inline]
    fn environment(&mut self, _stage: &mut S, _slot: u16) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Store `value` to environment slot `slot`, or with `initialize` define it as the first value
    /// of its binding (`environment::environment_slot_define`) rather than store to an initialized
    /// one (`environment_slot_store`); `None` where the frame cannot, leaving the binding rules (an
    /// uninitialized or constant binding, a `with` scope) to the host.
    #[inline]
    fn environment_write(
        &mut self,
        _stage: &mut S,
        _slot: u16,
        _value: S::Word,
        _initialize: bool,
    ) -> Option<()> {
        None
    }

    /// Copy register `source` into environment slot `slot` with every fact it carries, where the frame keeps
    /// its environment locals as its own slots (a closed function's environment, scalar-replaced): a value the
    /// frame holds by its Static fact alone moves with no word. `None` where it keeps no such slots.
    #[cfg(not(stencil_build))]
    #[inline]
    fn environment_copy(&mut self, _stage: &mut S, _slot: u16, _source: Register) -> Option<()> {
        None
    }

    /// The count of the arguments binding in local `slot`, an int32 word; `None` where the
    /// binding is not one only kept values answer.
    #[inline]
    fn arguments_length(&mut self, _stage: &mut S, _slot: u16) -> Option<(S::Word, Self::Fact)> {
        None
    }
    /// The element `index` (a word) of the arguments binding in local `slot`, where the frame holds
    /// its kept values (a keeping activation's); `None` leaves it to the row's miss.
    #[inline]
    fn argument(
        &mut self,
        _stage: &mut S,
        _slot: u16,
        _index: S::Word,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The word of the `arguments` binding in local `slot` where the frame keeps the activation's
    /// arguments unmaterialized (`KeptArguments`): the marker a forwarding read passes on, or the object
    /// the binding makes at its last read; a frame's binding is read as the general path reads it. The
    /// staged local read asks it before the slot's own word (`read_arguments_binding`). `None` where the
    /// frame has no such binding, leaving the read to the slot and the row's miss.
    #[inline]
    fn arguments_binding(&mut self, _stage: &mut S, _slot: u16) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The by-name read of `atom` through the running window activation's scope chain (its `with`
    /// objects, then its dynamic bindings), defining `destination` and, for a call, `receiver`; `None`
    /// where the frame does not decide it, which leaves the name to the row's miss.
    #[inline]
    fn scoped_name(
        &mut self,
        _stage: &mut S,
        _destination: Register,
        _receiver: Option<Register>,
        _atom: Atom,
    ) -> Option<()> {
        None
    }

    /// Store `value` to `atom` through the running window activation's scope chain: the `with` object
    /// that has the name takes it. `None` where no object does, or the frame cannot decide it.
    #[inline]
    fn scoped_store(&mut self, _stage: &mut S, _atom: Atom, _value: S::Word) -> Option<()> {
        None
    }

    /// Store `value` to local `slot` through the running window activation's scope chain (the `with`
    /// object that has the local's name takes it). `None` where no object does, or the frame cannot decide it.
    #[inline]
    fn scoped_local_store(&mut self, _stage: &mut S, _slot: u16, _value: S::Word) -> Option<()> {
        None
    }
}
