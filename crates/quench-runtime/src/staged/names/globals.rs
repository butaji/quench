//! The global-name rows: the `typeof` and write of a global, the function naming, the script-top-level
//! lexical reads and writes, and the global-name read a tier's binding proof decides.
use crate::staged::ArenaStage;
use crate::staged::CallKind;
use crate::bytecode::Atom;
use super::super::{Constant, GlobalBinding};
use super::*;
use crate::typed_ir::Type;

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

/// The host's step `name`, storing the register `source` where it has one, defining `destination` where
/// it has one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn host_name<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    name: GlobalName,
    (source, destination): (Option<Register>, Option<Register>),
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.heap_write();
    stage.call(CallKind::Guest);
    let answer = frame.global_name(stage, name, source);
    defining(stage, frame, answer, destination)
}

/// `GlobalTypeof`: the frame's own `typeof` of the global, else the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn global_typeof<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (atom, site): (Atom, u16),
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    match frame.global_typeof(stage, destination, atom, site) {
        Some(()) => Step::Value(stage.constant(0)),
        None => host_name(
            stage,
            frame,
            GlobalName::Typeof { atom, site },
            (None, Some(destination)),
        ),
    }
}

/// `SetFunctionName`: the frame's own naming of the function in `function`, which defines no register;
/// where the frame holds no naming, the row leaves to the interpreter.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn set_function_name<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    function: Register,
    (name, site): (Atom, u16),
) -> Step<S::Word, F::Control> {
    let word = frame.tagged(stage, function);
    stage.heap_write();
    match frame.set_function_name(stage, word, name, site) {
        Some(()) => Step::Value(word),
        None => Step::Unresolved,
    }
}

/// `GlobalWrite`: the frame's own store to the global name, else the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn global_write<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    (atom, site, initialize): (Atom, u16, bool),
) -> Step<S::Word, F::Control> {
    let value = frame.tagged(stage, source);
    // A window whose names resolve through its scope stores to the `with` object that has the name first.
    stage.heap_write();
    if frame.scoped_store(stage, atom, value).is_some() {
        return Step::Value(value);
    }
    stage.heap_write();
    stage.call(CallKind::Guest);
    match frame.global_write(stage, source, site, value, initialize) {
        Some(()) => Step::Value(value),
        None => host_name(
            stage,
            frame,
            GlobalName::Write {
                atom,
                site,
                initialize,
            },
            (Some(source), None),
        ),
    }
}

/// `GlobalLexicalLoad`: the initialized binding the declaration names, where the frame proves only it
/// answers the name (`GlobalFrame::global_lexical_declared`); else the VM's read, which raises in a
/// dead zone and searches a scope that may shadow the name.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn global_lexical_load<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (declaration, site): (u32, u16),
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    match frame.global_lexical_declared(stage, declaration) {
        read @ Some(_) => defined(stage, frame, destination, read),
        None => host_name(
            stage,
            frame,
            GlobalName::LexicalLoad { declaration, site },
            (None, Some(destination)),
        ),
    }
}

/// `GlobalLexicalStore`: an assignment of an initialized, mutable binding written by the frame under the
/// load's proof (`GlobalFrame::global_lexical_assign`); a declaration's initialization, which ends the
/// dead zone, and every other store are the VM's, which make its errors.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn global_lexical_store<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    (declaration, site, initialize): (u32, u16, bool),
) -> Step<S::Word, F::Control> {
    stage.heap_write();
    if !initialize && let Some(value) = frame.global_lexical_assign(stage, declaration, source) {
        return Step::Value(value);
    }
    host_name(
        stage,
        frame,
        GlobalName::LexicalStore {
            declaration,
            site,
            initialize,
        },
        (Some(source), None),
    )
}

/// The global-name read, by what the frame's binding time leaves known of it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn global_row<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    (atom, site): (Atom, u16),
    proof: S::Proof,
) -> Option<()> {
    match frame.global_binding(&proof) {
        GlobalBinding::Constant(value) => frame.global_constant(stage, destination, value),
        GlobalBinding::Held { value, ty } => frame.global_held(stage, destination, value, ty),
        GlobalBinding::Frozen { value, ty } => {
            stage.heap_read();
            frame.global_frozen(stage, destination, atom, site, value, ty, proof)
        }
        GlobalBinding::Lexical { address } => {
            stage.heap_read();
            frame.global_lexical(stage, destination, address, proof)
        }
        GlobalBinding::Dynamic => {
            stage.heap_read();
            stage.call(CallKind::Guest);
            frame.global_read(stage, destination, atom, site, Type::ANY, proof)
        }
        GlobalBinding::Typed { ty } => {
            stage.heap_read();
            stage.call(CallKind::Guest);
            frame.global_read(stage, destination, atom, site, ty, proof)
        }
        GlobalBinding::Unbound => None,
    }
}

/// `LoadName`: the global the frame resolves, whose call receiver is `undefined`; else the VM's
/// read, or a call's read of the callee and its `this` (`name_call`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn load_name<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (destination, receiver): (Register, Option<Register>),
    (atom, site): (Atom, u16),
    proof: S::Proof,
) -> Step<S::Word, F::Control> {
    // A window whose names resolve through its scope reads the `with` object or dynamic binding that has the name first.
    if frame
        .scoped_name(stage, destination, receiver, atom)
        .is_some()
    {
        return Step::Value(stage.constant(0));
    }
    // A name no binding holds raises its ReferenceError, which the frame holds (`GlobalBinding::Unbound`).
    if let GlobalBinding::Unbound = frame.global_binding(&proof) {
        return unbound_name(stage, frame, destination, atom);
    }
    match (
        global_row(stage, frame, destination, (atom, site), proof),
        receiver,
    ) {
        (None, None) => host_name(
            stage,
            frame,
            GlobalName::Load { atom, site },
            (None, Some(destination)),
        ),
        (None, Some(receiver)) => name_call(stage, frame, (destination, receiver), (atom, site)),
        (Some(()), receiver) => {
            undefined_receiver(stage, frame, receiver);
            Step::Value(stage.constant(0))
        }
    }
}

/// `LoadNameCall`'s read by the host: the callee to `destination` and its `this` to `receiver`.
fn name_call<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (destination, receiver): (Register, Register),
    (atom, site): (Atom, u16),
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.call(CallKind::Guest);
    let Some([(callee, callee_fact), (this, this_fact)]) = frame.name_call(stage, atom, site) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, callee, callee_fact);
    frame.write(stage, receiver, this, this_fact);
    Step::Value(callee)
}

/// `LoadName` of a name no binding holds: the ReferenceError the frame raises, else the VM's read.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unbound_name<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    atom: Atom,
) -> Step<S::Word, F::Control> {
    stage.allocate(AllocKind::Record);
    match frame.global_unbound(stage, destination, atom) {
        Some(()) => frame
            .raise(stage, destination)
            .map_or(Step::Unresolved, Step::Control),
        None => Step::Unresolved,
    }
}

/// The call receiver of a resolved global name: `undefined`, where the call has a receiver register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn undefined_receiver<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    receiver: Option<Register>,
) {
    if let Some(receiver) = receiver {
        let (word, fact) = frame.constant(stage, Constant::UNDEFINED);
        frame.write(stage, receiver, word, fact);
    }
}
