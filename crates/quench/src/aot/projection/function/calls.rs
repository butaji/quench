//! The calls a function's rows decode, realized as direct calls of closed functions and as constructions. What a call
//! is and how its callee leaves are the solve's sealed answers (`Proofs::target_at`, `Proofs::exit_of`). A call passes
//! each argument, and its receiver, only with the `Passable` proof that the value may leave the activation
//! (`HeldLifetime::passable`).
use super::super::refusal::Missing;
use super::allocated::Emitted;
use quench_layers::engine::closed::MessageWrite;
use super::Definer;
use super::Signature;
use quench_layers::engine::closed::{AllocatedRecord, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::closed_numbers::Absent;
use quench_runtime::staged::lifetime::{Passable, Placed, Proven, passable};
use quench_facts::held::{StoredValue};
use quench_runtime::staged::proofs::RowFacts;
use quench_runtime::staged::proofs::{BodyExit, Site, Target};
use quench_facts::thrown::Thrown;
use quench_runtime::staged::{Invocation, Receiver};

/// A declared function a call of it is realized by: its declaration, its signature, and how it leaves.
struct Declared {
    number: u32,
    signature: Signature,
    exit: BodyExit,
}

/// An argument register with the proof its value may be passed to the callee. Linear: its `passable` is spent by the one
/// word the call passes.
struct Passed {
    register: Register,
    passable: Passable,
}

/// A word a call passes its callee. An argument or a constructed or register receiver carries the `Passable` its value
/// may leave the activation under. The function's own `this` and an absent receiver carry none: the solve has no
/// lifetime for `this`, and an absent word names no record, so they pass raw.
enum Passing {
    Proven(Proven<ir::Value, Passable>),
    Raw(ir::Value),
}

impl Passing {
    /// The word the backend's call takes: the proof is spent here, at the emitter.
    fn into_word(self) -> ir::Value {
        match self {
            Self::Proven(proven) => proven.into_word(),
            Self::Raw(word) => word,
        }
    }
}

impl Definer<'_, '_, '_> {
    /// The call a row decoded, realized: a host edge the build knows, or a direct call of the
    /// one closed function its callee's facts name. Whether control falls into the next instruction.
    pub(super) fn call(
        &mut self,
        pc: usize,
        site: Invocation,
        message: Option<MessageWrite>,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        if site.forwards {
            return Err(Missing::Forwarding);
        }
        let (program, _) = self.module.set.function(self.source);
        let arguments = site.arguments.registers(&program.method_arguments);
        match self.proven(|proofs| proofs.target_at(self.index, pc)) {
            Target::Direct(body) => self.direct(pc, site, body, arguments, before),
            // An `Array` construction with a dense length, or an Error record: its record is the storage's, and an Error
            // record's message is the row's write (`write_message`).
            Target::Allocated(made) => {
                let record = self.allocate_made(made)?;
                self.write_message(message, record.record().word(), before)?;
                self.complete_call(site, Some(record), None, before)
            }
            // A `super(...)` of a known parent runs the parent's body with `this`; of an Error base it tags `this`.
            Target::Super(body) => self.super_direct(pc, site, body, arguments, before),
            Target::SuperError(_) => self.super_error(site, message, before),
            // A finite set of closures is not one body the projection lowers: it refuses as before.
            Target::Among(_) | Target::Ambiguous => Err(Missing::AmbiguousCallee),
            // A line or a clock read is the closed frame's (`ClosedPlans::line`, `ClosedPlans::clock`), never a call here.
            Target::Line | Target::Clock | Target::Unresolved => Err(Missing::UnresolvedCallee),
        }
    }

    /// A direct call of the closed function `callee`, its arguments passed by its signature.
    fn direct(
        &mut self,
        pc: usize,
        site: Invocation,
        callee: u32,
        arguments: impl Iterator<Item = Register> + Clone,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let exit = self.lowerable_exit(callee)?;
        let (number, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or(Missing::CalleeNotReached)?;
        let declared = Declared { number, signature, exit };
        let arguments = self.passables(arguments)?;
        self.invoke(pc, site, declared, arguments, before)
    }

    /// The call of a declared function, passed by its signature, whose result the call's site takes.
    fn invoke(
        &mut self,
        pc: usize,
        site: Invocation,
        declared: Declared,
        arguments: Vec<Passed>,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let Declared { number, signature, exit } = declared;
        let constructed = match site.receiver {
            Receiver::Allocated => Some(self.allocate(pc, site.result)?),
            _ => None,
        };
        let record = constructed.as_ref().map(Emitted::record);
        let passed = self.pass(&signature, (site.receiver, record), arguments, before)?;
        let words: Vec<ir::Value> = passed.into_iter().map(Passing::into_word).collect();
        let abi = self.module.image.abi(&signature);
        let reference = super::super::module::import(self.builder, number, abi);
        // Under the row's handler where it lies in a try: the callee may throw out of itself, which resumes there.
        let results = match self.catching {
            Some(handler) => code::call_protected(self.builder, reference, &words, handler),
            None => code::call(self.builder, reference, &words),
        };
        if exit == BodyExit::NoReturn {
            // The callee never returns normally, so nothing after the call runs.
            code::unreachable(self.builder);
            return Ok(false);
        }
        let result = results.first().copied().zip(signature.returned);
        self.complete_call(site, constructed, result, before)
    }

    /// The `super(...)` of a known parent: its body runs with the derived `this` as its receiver, and the construction
    /// answers that `this`, not the body's return.
    fn super_direct(
        &mut self,
        pc: usize,
        site: Invocation,
        callee: u32,
        arguments: impl Iterator<Item = Register> + Clone,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let this = self.this.ok_or(Missing::NoThis)?;
        let result = site.result;
        if !self.direct(pc, site, callee, arguments, before)? {
            return Ok(false);
        }
        self.write(result, this, Rep::Word, before)?;
        Ok(true)
    }

    /// The `super(...)` of an Error base: the derived `this` is tagged an Error record, its message written by the row's
    /// write (`write_message`); the construction answers `this`.
    fn super_error(
        &mut self,
        site: Invocation,
        message: Option<MessageWrite>,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let this = self.this.ok_or(Missing::NoThis)?;
        self.write_message(message, this, before)?;
        self.write(site.result, this, Rep::Word, before)?;
        Ok(true)
    }

    /// How the closed function `callee` leaves, where a call of it lowers. A throw out of it lowers as the throw edge
    /// does, which unwinds to the frames' handlers, unless the thrown value is one no edge prints (`Thrown::Other`).
    pub(super) fn lowerable_exit(&self, callee: u32) -> Result<BodyExit, Missing> {
        match self.proven(|proofs| proofs.exit_of(callee)).ok_or(Missing::NotReached { function: callee })? {
            // A throw of a value no edge prints refuses. Any other kind set lowers: each throw passes its own kind, and a
            // catch that binds a mixed set reads it at run time (`catch::bound`).
            BodyExit::Throws(kinds) if kinds.contains(Thrown::Other) => Err(Missing::ThrowOf(Thrown::Other)),
            exit @ (BodyExit::Returns | BodyExit::NoReturn | BodyExit::Throws(_)) => Ok(exit),
        }
    }

    fn complete_call(
        &mut self,
        site: Invocation,
        constructed: Option<Emitted>,
        returned: Option<(ir::Value, Rep)>,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        match (constructed, returned) {
            (Some(record), _) => self.bind(site.result, record, before)?,
            (None, Some((value, rep))) => self.write(site.result, value, rep, before)?,
            (None, None) => {}
        }
        if site.returns {
            let returnable = self.returned_value()?;
            self.ret(site.result, returnable, before)?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Each argument register with the proof its value may be passed, in argument order: a refusal where one may not.
    /// Argument `position` binds the callee's parameter `position + 1` (index 0 is `this`).
    fn passables(&self, registers: impl Iterator<Item = Register>) -> Result<Vec<Passed>, Missing> {
        let mut passed = Vec::new();
        for (position, register) in registers.enumerate() {
            let passable = self.passable_at(position + 1, register)?;
            passed.push(Passed { register, passable });
        }
        Ok(passed)
    }

    /// The proof that the value register `register` of the row being defined may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`): the solve's `Passable` for it, a refusal where it has none.
    pub(super) fn passable_at(&self, index: usize, register: Register) -> Result<Passable, Missing> {
        let held = self.proven(|proofs| proofs.lifetime_at(self.index, self.row, register));
        self.proven(|proofs| proofs.passable_at(self.index, self.row, index, register))
            .ok_or(Missing::Escapes { via: "a call argument", held })
    }

    /// The arguments of a call, passed by the callee's signature: the constructed or receiver `this`, then each
    /// parameter's argument word. Each word leaves its activation only under its `Passable`.
    fn pass(
        &mut self,
        signature: &Signature,
        (receiver, constructed): (Receiver, Option<AllocatedRecord>),
        arguments: Vec<Passed>,
        before: &RowFacts,
    ) -> Result<Vec<Passing>, Missing> {
        let mut passed = Vec::with_capacity(signature.params.len());
        if signature.this {
            let this = match (receiver, constructed) {
                (_, Some(record)) => {
                    let held = record.held();
                    let passable = passable(held).ok_or(Missing::Escapes { via: "a constructed receiver", held })?;
                    Passing::Proven(passable.carry(record.word()))
                }
                (Receiver::Register(register), _) => {
                    let passable = self.passable_at(0, register)?;
                    let word = self.operand(Operand::register(register), Rep::Word, before)?;
                    Passing::Proven(passable.carry(word))
                }
                (Receiver::This { path: None }, _) => Passing::Raw(self.this.ok_or(Missing::NoThis)?),
                _ => Passing::Raw(code::absent(self.builder, Absent::Undefined)),
            };
            passed.push(this);
        }
        let params = &signature.params[usize::from(signature.this)..];
        let mut slots: Vec<Option<Passed>> = arguments.into_iter().map(Some).collect();
        for ((&(parameter, _), &rep), &ty) in
            signature.homes.iter().zip(&signature.passed).zip(params)
        {
            let Passed { register: argument, passable, .. } = slots
                .get_mut(usize::from(parameter))
                .and_then(|slot| slot.take())
                .ok_or(Missing::UnpassedParameter)?;
            let word = self.operand(Operand::register(argument), rep, before)?;
            debug_assert_eq!(self.builder.func().dfg.value_type(word), ty);
            passed.push(Passing::Proven(passable.carry(word)));
        }
        Ok(passed)
    }
}
