//! The common name, local and protocol step types used by staged operations.

use crate::bytecode::{Atom, Register};

/// A global-name step the host makes by the binding rules of the running activation
/// (`HostStepFrame::global_name`): a name's read, `typeof` and write, and a script-top-level lexical
/// binding's load and store.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlobalName {
    /// The closed host's immutable argument binding, including absent arguments.
    Argument(u32),
    /// The value of the name `atom` through cache `site` (`Vm::load_name`: a `with` scope, a global, an
    /// uninitialized binding).
    Load { atom: Atom, site: u16 },
    /// The `typeof` name of the global `atom` through cache `site`.
    Typeof { atom: Atom, site: u16 },
    /// The store to the global name `atom` through cache `site`, `initialize` for a declaration.
    Write {
        atom: Atom,
        site: u16,
        initialize: bool,
    },
    /// The script-top-level binding `declaration` names, read through cache `site` (`LoadGlobalLexical`).
    LexicalLoad { declaration: u32, site: u16 },
    /// The store to the script-top-level binding `declaration` names, through cache `site`, `initialize`
    /// for a declaration (`StoreGlobalLexical`).
    LexicalStore {
        declaration: u32,
        site: u16,
        initialize: bool,
    },
}

/// A step over the running activation's locals the host makes by its binding rules
/// (`HostStepFrame::local_step`): an environment slot's load or store, the length or an element of its
/// `arguments` binding, and an iteration's clone of its environment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocalStep {
    /// The environment local `slot` (`LoadEnvLocal`).
    Load { slot: u16 },
    /// The store to the environment local `slot`, by the binding rules (a `with` scope, TDZ, a constant),
    /// `initialize` where it declares the binding (`StoreEnvLocal`).
    Store { slot: u16, initialize: bool },
    /// The length of the arguments binding in local `slot` (`ArgumentsLength`).
    ArgumentsLength { slot: u16 },
    /// The element at the index operand of the arguments binding in local `slot` (`ArgumentGet`).
    Argument { slot: u16 },
    /// The clone of the activation's environment by its clone plan `plan` (`CloneEnv`), which defines no
    /// register.
    Clone { plan: u32 },
    /// The read of local `slot` by the binding rules (its dead zone raises), wherever the activation keeps
    /// it (`LoadLocal`).
    Read { slot: u16 },
    /// The store to local `slot` by the function-name, dead-zone and constant rules, `initialize` where it
    /// declares the binding (`StoreLocal`).
    Assign { slot: u16, initialize: bool },
    /// The dead zone of local `slot` opened, wherever the activation keeps it (`InitializeTdz`), which
    /// defines no register.
    Open { slot: u16 },
}

impl LocalStep {
    /// Whether the step reads or writes the running activation's locals or `arguments`: its owner is the
    /// activation's (`Vm::running_owner`), not the innermost frame's, which beside the lane's frameless
    /// activations is their caller's. A clone names its frame's environment.
    pub const fn names_activation(self) -> bool {
        !matches!(self, Self::Clone { .. })
    }
}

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
