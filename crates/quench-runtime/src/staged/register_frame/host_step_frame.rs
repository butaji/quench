//! The host part of a register frame: the steps a row's words leave to the host, each a typed capability
//! the frame answers in place by the interpreter's own definition.

use crate::bytecode::Atom;
use super::{Frame, GatheredCall, GlobalName, LocalStep, Protocol, Stage};
use crate::bytecode::Register;
use quench_facts::host_edges::HostEdge;
use crate::staged::Strictness;
use quench_facts::host_edges::HostEdge;

/// A frame's answer to the steps a row leaves to the host; a frame with no host declines each, leaving the
/// instruction to the interpreter.
pub trait HostStepFrame<S: Stage>: Frame<S> {
    /// The iteration, spread, literal, class, name or Wasm host step `step` over its operand registers,
    /// by the interpreter's own definition: the word it defines (a placeholder where it defines none) with
    /// the fact the frame keeps of it. `None` where the frame has no host or no fast arm of the step, or the
    /// step raised, leaving the instruction to the interpreter.
    #[inline]
    fn protocol(
        &mut self,
        _stage: &mut S,
        _step: Protocol,
        _operands: [Option<Register>; 2],
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }
    /// The global-name step `name` by the binding rules of the running activation, storing the register
    /// `source` where it has one: the word it defines (a placeholder where it defines none) with the fact the
    /// frame keeps of it. `None` where the frame has no host, or the step raised, leaving the instruction to
    /// the interpreter.
    #[inline]
    fn global_name(
        &mut self,
        _stage: &mut S,
        _name: GlobalName,
        _source: Option<Register>,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// A call's read of the name `atom` through cache `site` by the binding rules of the running
    /// activation (`LoadNameCall`): the callee and its `this` (a `with` object holding the name, else
    /// `undefined`), each with the fact the frame keeps of it. `None` where the frame has no host, or the
    /// read raised, leaving the instruction to the interpreter.
    fn name_call(
        &mut self,
        _stage: &mut S,
        _atom: Atom,
        _site: u16,
    ) -> Option<[(S::Word, Self::Fact); 2]> {
        None
    }

    /// The step `step` over the running activation's locals by its binding rules, over the register
    /// `operand` where it takes one (a stored value, an `arguments` index): the word it defines (a
    /// placeholder where it defines none) with the fact the frame keeps of it. `None` where the frame has no
    /// host or does not hold the locals, or the step raised, leaving the instruction to the interpreter.
    #[inline]
    fn local_step(
        &mut self,
        _stage: &mut S,
        _step: LocalStep,
        _operand: Option<Register>,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// Apply `array` to `site`, owning its result write as for `call_helper`.
    /// Declining leaves the VM to gather the arguments.
    #[inline]
    fn call_array(&mut self, _stage: &mut S, _site: &crate::staged::Invocation, _array: Register) -> Option<S::Word> {
        None
    }

    /// The call `call` whose arguments the VM gathers (a spread call, a `super(...)` construction): the
    /// value it returns with the fact the frame keeps of it. `None` where the frame has no host, or the call
    /// raised, leaving the instruction to the interpreter.
    #[inline]
    fn gathered_call(
        &mut self,
        _stage: &mut S,
        _call: GatheredCall,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// `base[key]` of a for-in's enumerated read whose state's memo did not answer, by the VM's element read:
    /// the value with the fact the frame keeps of it. `None` where the frame has no host, or the read raised,
    /// leaving the instruction to the interpreter.
    #[inline]
    fn enumerated_get(
        &mut self,
        _stage: &mut S,
        _base: Register,
        _key: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// `delete base[key]` by the VM's deletion of a reference (a non-configurable property, a proxy, an exotic
    /// object), which refuses by throwing where the strictness `T` or the running function is strict: the boolean it
    /// defines with the fact the frame keeps of it. `None` where the frame has no host, or the deletion raised,
    /// leaving the instruction to the interpreter.
    #[inline]
    fn delete_reference<T: Strictness>(
        &mut self,
        _stage: &mut S,
        _base: Register,
        _key: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The next key of the for-in state in register `state`, `Value::DELETED` once none is left (which takes the
    /// loop's exit), with the fact the frame keeps of it. `None` where the frame has no host or its fast arm does
    /// not prove the snapshot current, or the step raised, leaving the instruction to the interpreter.
    #[inline]
    fn for_in_next(&mut self, _stage: &mut S, _state: Register) -> Option<(S::Word, Self::Fact)> {
        None
    }
    /// The host edge `edge` called over `args`, the words of its parameters' wires (`HostEdge::row`), by the caller's
    /// edge emitter: the word its first result defines with the fact the frame keeps of it, a placeholder where it
    /// returns none. `None` where the frame has no edges, or the call declines, leaving the instruction to the interpreter.
    #[inline]
    fn host_edge(&mut self, _stage: &mut S, _edge: HostEdge, _args: &[S::Word]) -> Option<(S::Word, Self::Fact)> {
        None
    }
    /// ToPropertyKey of the register `source` where its word is no direct string (a row decides those): the key
    /// the frame defines with the fact it keeps of it. `None` where the frame has no host, or the conversion
    /// raised or would run guest code the frame does not run, leaving the instruction to the interpreter.
    #[inline]
    fn property_key(&mut self, _stage: &mut S, _source: Register) -> Option<(S::Word, Self::Fact)> {
        None
    }
}
