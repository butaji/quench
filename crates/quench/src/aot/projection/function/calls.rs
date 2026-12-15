//! The calls a function's rows decode, realized as direct calls of closed functions and as constructions. What a call
//! is and how its callee leaves are the solve's sealed answers (`Proofs::target_at`, `Proofs::exit_of`). A call passes
//! each argument, and its receiver, only with the `Passable` proof that the value may leave the activation
//! (`HeldLifetime::passable`).
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::Definer;
use super::Signature;
use quench_layers::engine::closed::{AllocatedRecord, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::edge_checks::EdgeTest;
use quench_runtime::staged::closed_numbers::Absent;
use quench_runtime::staged::error_class::CLASS_WORD;
use quench_runtime::staged::sealed::{Held, Place};
use quench_runtime::staged::lifetime::{Passable, Placement, Proven, StoredValue};
use quench_runtime::staged::proofs::RowFacts;
use quench_runtime::staged::proofs::{Exit, RepResult, Site, Target};
use quench_runtime::staged::thrown::Thrown;
use quench_runtime::staged::{Invocation, Receiver};

/// A declared function a call of it is realized by: its declaration, its signature, and how it leaves.
struct Declared {
    number: u32,
    signature: Signature,
    exit: Exit,
}

/// An argument register with the proof its value may be passed to the callee, and the representation the solve proves
/// it takes before the call (`RegisterFacts::rep`), which the callee's edge test reads. Linear: its `passable` is spent
/// by the one word the call passes.
struct Passed {
    register: Register,
    passable: Passable,
    rep: RepResult,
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
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        if site.forwards {
            return Err(Missing::Forwarding);
        }
        let (program, _) = self.module.set.function(self.source);
        let arguments = site.arguments.registers(&program.method_arguments);
        match self.proven(|proofs| proofs.target_at(self.index, pc)) {
            Target::Line => self.line(arguments, pc, before),
            Target::Direct(body) => self.direct(pc, site, body, arguments, before),
            Target::Clock => {
                let value = self.edge(Edge::TimeValue, &[])[0];
                self.complete_call(site, None, Some((value, Rep::Float64)), before)
            }
            // An `Array` construction with a dense length, or an Error record: its record is the storage's.
            Target::Allocated(made) => {
                let record = self.allocate_made(made, arguments, before)?;
                self.complete_call(site, Some(record), None, before)
            }
            // A `super(...)` of a known parent runs the parent's body with `this`; of an Error base it tags `this`.
            Target::Super(body) => self.super_direct(pc, site, body, arguments, before),
            Target::SuperError(record) => self.super_error(record, site, arguments, before),
            // A finite set of closures is not one body the projection lowers: it refuses as before.
            Target::Among(_) | Target::Ambiguous => Err(Missing::AmbiguousCallee),
            Target::Unresolved => Err(Missing::UnresolvedCallee),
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
        if !self.edge_tests(pc, &arguments, before)? {
            return Ok(false);
        }
        self.invoke(pc, site, declared, arguments, before)
    }

    /// Emits the one test the closed solve proves of the call at `pc` (`EdgeCheck`): the tested argument must hold its
    /// declared languages, else a cold path raises the TypeError. The callee emits nothing. Returns whether control
    /// falls into the call: a test that always raises ends the row.
    fn edge_tests(&mut self, pc: usize, passed: &[Passed], before: &RowFacts) -> Result<bool, Missing> {
        let Some(check) = self.proven(|proofs| proofs.edge_check_at(self.index, pc)) else {
            return Ok(true);
        };
        let argument = check.argument();
        let edge = passed.get(usize::from(argument)).ok_or(Missing::UnpassedParameter)?;
        let register = edge.register;
        let rep = edge
            .rep
            .map_err(|why| Missing::Representation(why.to_string()))?
            .ok_or(Missing::UntestedEdge { argument })?;
        match check.test(rep) {
            EdgeTest::Holds => Ok(true),
            EdgeTest::Never => {
                self.raise_type_error();
                Ok(false)
            }
            EdgeTest::WordIn(words) => {
                let word = self.operand(Operand::register(register), Rep::Word, before)?;
                self.test_word(word, &words);
                Ok(true)
            }
            EdgeTest::ClassIn { nullish, classes } => {
                let word = self.operand(Operand::register(register), Rep::Word, before)?;
                self.test_class(word, &nullish, &classes);
                Ok(true)
            }
            EdgeTest::Untested => Err(Missing::UntestedEdge { argument }),
        }
    }

    /// Continues where the word `word` is one of `words`, else on a cold path that raises the TypeError.
    fn test_word(&mut self, word: ir::Value, words: &[i64]) {
        let pass = self.builder.create_block();
        let fail = code::cold_block(self.builder);
        self.branch_word_in(word, words, (pass, fail));
        self.builder.switch_to_block(fail);
        self.raise_type_error();
        self.builder.switch_to_block(pass);
    }

    /// Continues where the word `word` is one of `nullish`, or a record whose class word is one of `classes`, else on a
    /// cold path that raises the TypeError. A record is read only past the null test, so its class word is in memory.
    fn test_class(&mut self, word: ir::Value, nullish: &[i64], classes: &[i64]) {
        let pass = self.builder.create_block();
        let fail = code::cold_block(self.builder);
        let (records, absent) = (self.builder.create_block(), self.builder.create_block());
        code::branch_on_nullish(self.builder, word, records, absent);
        self.builder.switch_to_block(absent);
        self.branch_word_in(word, nullish, (pass, fail));
        self.builder.switch_to_block(records);
        let class_word = code::field_read(self.builder, word, Place::word(CLASS_WORD, Held::Word));
        let arms: Vec<(u32, ir::Block)> = classes.iter().map(|&class| (class as u32, self.builder.create_block())).collect();
        code::dispatch(self.builder, class_word, &arms, fail);
        for (_, arm) in arms {
            self.builder.switch_to_block(arm);
            code::jump(self.builder, pass, &[]);
        }
        self.builder.switch_to_block(fail);
        self.raise_type_error();
        self.builder.switch_to_block(pass);
    }

    /// Branches to `pass` where `word` is one of `words` (a chain of compares, the last one to `fail`), else to `fail`.
    fn branch_word_in(&mut self, word: ir::Value, words: &[i64], (pass, fail): (ir::Block, ir::Block)) {
        let Some((last, rest)) = words.split_last() else {
            code::jump(self.builder, fail, &[]);
            return;
        };
        for &bits in rest {
            let is = code::word_is(self.builder, word, bits);
            let next = self.builder.create_block();
            code::branch(self.builder, is, pass, next);
            self.builder.switch_to_block(next);
        }
        let is = code::word_is(self.builder, word, *last);
        code::branch(self.builder, is, pass, fail);
    }

    /// Raises the TypeError of a failed edge test: the type-error edge, which never returns.
    fn raise_type_error(&mut self) {
        self.edge(Edge::TypeError, &[]);
        code::unreachable(self.builder);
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
        if exit == Exit::NoReturn {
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

    /// The `super(...)` of an Error base: the derived `this`, the one record `record` names, is tagged an Error record
    /// holding the call's message (its first argument, or the empty string where it passes none). The message word is the
    /// storage's `MESSAGE_WORD`, written as a fresh Error record's is (`allocate_made`); the construction answers `this`.
    fn super_error(
        &mut self,
        record: Site,
        site: Invocation,
        mut arguments: impl Iterator<Item = Register>,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let this = self.this.ok_or(Missing::NoThis)?;
        // A record kept in registers has no memory for its message word.
        if self.proof_of(record).placement() == Placement::Register {
            return Err(Missing::Storage("an Error record kept in registers".into()));
        }
        let message = arguments.next().filter(|&register| !self.undefined_message(register));
        if let Some(register) = message {
            // The message is held by the record, so it must outlive the activation the record is built in.
            self.returnable_at(register)?.spend();
        }
        let place = self
            .module
            .storage
            .error_message(record)
            .ok_or_else(|| Missing::Storage("an Error record with no message place".into()))?;
        let stored = self.message_proof(message, record)?;
        let word = self.message_word(message, before)?;
        code::field_write(self.builder, this, place, StoredValue::with(word, stored));
        self.write(site.result, this, Rep::Word, before)?;
        Ok(true)
    }

    /// How the closed function `callee` leaves, where a call of it lowers. A throw out of it lowers as the throw edge
    /// does, which unwinds to the frames' handlers, unless the thrown value is one no edge prints (`Thrown::Other`).
    fn lowerable_exit(&self, callee: u32) -> Result<Exit, Missing> {
        match self.proven(|proofs| proofs.exit_of(callee)).ok_or(Missing::NotReached { function: callee })? {
            // A throw of a value no edge prints refuses. Any other kind set lowers: each throw passes its own kind, and a
            // catch that binds a mixed set reads it at run time (`catch::bound`).
            Exit::Throws(kinds) if kinds.contains(Thrown::Other) => Err(Missing::ThrowOf(Thrown::Other)),
            exit @ (Exit::Returns | Exit::NoReturn | Exit::Throws(_)) => Ok(exit),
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
            let rep = self.proven(|proofs| proofs.register_facts(self.index, self.row, register)).rep();
            passed.push(Passed { register, passable, rep });
        }
        Ok(passed)
    }

    /// The proof that the value register `register` of the row being defined may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`): the solve's `Passable` for it, a refusal where it has none.
    fn passable_at(&self, index: usize, register: Register) -> Result<Passable, Missing> {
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
                    let passable = held.passable().ok_or(Missing::Escapes { via: "a constructed receiver", held })?;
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
