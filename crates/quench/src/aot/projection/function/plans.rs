//! The plans the running instruction's row reads (`ClosedPlans`), planned from the solve's facts at its pc: the host value,
//! the field, element and environment plans, the allocation a literal makes, the Error record's message (`message`), and the
//! call the row realizes (`CallPlan`: a direct call's ABI and its words' `Passable` proofs, or the record a call makes).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::{Definer, Signature, source_of};
use quench_facts::thrown::Thrown;
use quench_layers::engine::closed::{AllocatedRecord, Answer, Argument, CallPlan, ClosedPlans, ClosedProofs, DirectCall, EdgeGuard, Made, Receiving, Rep};
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::lifetime::{Passable, passable as held_passable};
use quench_runtime::staged::proofs::{BodyExit, Making, RowFacts, Target};
use quench_runtime::staged::{CallOperation, Invocation, Operation, Receiver};

impl Definer<'_, '_, '_> {
    pub(super) fn plans(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<ClosedPlans, Missing> {
        let host = self.host_value(pc, before)?;
        let mut tickets = ClosedProofs::default();
        let target = self.proven(|proofs| proofs.target_at(self.index, pc));
        let call_plan = self.call_plan(pc, instruction, before, &target, &mut tickets)?;
        let static_result = self.static_result(pc, instruction)?;
        let (field, store) = self.field_plans(pc, static_result, &mut tickets)?;
        let (element_read, element_store, element_write) = self.element_plans(pc, &mut tickets).map_err(Missing::Storage)?;
        let made = self.making(pc)?;
        let environment = self.environment_plan(self.proven(|proofs| proofs.environment_at(self.index, pc)), &mut tickets)?;
        let truncated_sum = self.signature.wraps.proof_at(pc).map(|proof| tickets.wraps.push(proof));
        let error_message = self.error_message_plan(pc, instruction, &target, &mut tickets)?;
        Ok(ClosedPlans {
            allocated: made.as_ref().map(Emitted::record),
            text: self.text_host(pc),
            named: self.proven(|proofs| proofs.field_at(self.index, pc).map(|access| access.atom())),
            clock: matches!(target, Target::Clock),
            line: matches!(target, Target::Line),
            slot: environment,
            environment: true,
            generic: true,
            call: true,
            unobserved_return_count: self.proven(|proofs| proofs.unobserved_return_count(self.source)),
            truncated_sum,
            host,
            error_message,
            call_plan,
            field,
            store,
            element_read,
            element_store,
            element_write,
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            static_result,
            proofs: tickets,
            ..ClosedPlans::default()
        })
    }

    /// Whether the row at `pc` defines a value the build holds whole, `Rep::Static` where the solve proves it: a register
    /// its successors read so, or a binding's stored register, or a slot the function keeps as a plain local. The shared
    /// row takes this as `ClosedPlans::static_result` and defines no word for it. A script call is never Static here,
    /// since its effects run whatever it returns.
    fn static_result(&self, pc: usize, instruction: WideInstruction) -> Result<bool, Missing> {
        use quench_runtime::bytecode::{Decoder, FieldLayout, InstructionField};
        if let Some(slot) = self.proven(|proofs| proofs.open_at(self.index, pc)) {
            let (program, local) = self.module.set.function(source_of(self.module, self.index)?);
            return Ok(program.function(local as usize).plain_local(program, usize::from(slot)));
        }
        if instruction.op().makes_script_call() {
            return Ok(false);
        }
        let family = instruction.op().staged();
        let binding = matches!(family, Some(Decoder::Names | Decoder::Local));
        if !binding && !matches!(family, Some(Decoder::Value | Decoder::Literal | Decoder::Proved | Decoder::Property)) {
            return Ok(false);
        }
        if let Some(register) = instruction.defined_register() {
            let defined = self.proven(|proofs| proofs.rep_normal(self.index, pc, instruction, register));
            return Ok(homes::proven_rep(defined)? == Some(Rep::Static));
        }
        if binding && instruction.op().field_layout(InstructionField::A) == FieldLayout::Register {
            let stored = self.proven(|proofs| proofs.rep_at(self.index, pc, instruction.register_a()));
            return Ok(homes::proven_rep(stored)? == Some(Rep::Static));
        }
        Ok(false)
    }

    /// The call the row at `pc` realizes where its target is one the closed row emits: a direct or super call (its callee
    /// and words, `CallPlan::direct`), the record an `Array` or an Error construction makes, or an Error base's `this`
    /// (`CallPlan::made`). Its edge test is the solve's, with the representation each register holds before the call.
    fn call_plan(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        target: &Target,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<CallPlan>, Missing> {
        let (direct, made) = match target {
            Target::Direct(callee) => (self.direct_call(pc, instruction, before, *callee, Answer::Returned, tickets)?, None),
            Target::Super(callee) => (self.direct_call(pc, instruction, before, *callee, Answer::This, tickets)?, None),
            Target::Allocated(site) => (None, Some(Made::Record(self.allocate_made(*site)?.record().word()))),
            Target::SuperError(_) => {
                self.this.ok_or(Missing::NoThis)?;
                (None, Some(Made::This))
            }
            // A call row whose callee names no one function, or none the facts resolve, refuses; other rows have no call here.
            Target::Among(_) | Target::Ambiguous if self.site_at(instruction, before).is_some() => {
                return Err(Missing::AmbiguousCallee);
            }
            Target::Unresolved if self.site_at(instruction, before).is_some() => return Err(Missing::UnresolvedCallee),
            Target::Among(_) | Target::Ambiguous | Target::Line | Target::Clock | Target::Unresolved => return Ok(None),
        };
        let edge = match target {
            Target::Direct(_) | Target::Super(_) => self.edge_guard(pc),
            Target::Allocated(_) | Target::SuperError(_) | Target::Among(_) | Target::Ambiguous | Target::Line
            | Target::Clock | Target::Unresolved => None,
        };
        Ok(Some(CallPlan { edge, direct, made }))
    }

    /// The solve's edge test of the call at `pc`, with the representation each register holds before it (`EdgeGuard`).
    fn edge_guard(&self, pc: usize) -> Option<EdgeGuard> {
        let check = self.proven(|proofs| proofs.edge_check_at(self.index, pc))?;
        let registers = self.module.set.record(self.source).registers;
        let reps: Vec<Option<Rep>> = self.proven(|proofs| {
            (0..registers).map(|register| proofs.register_facts(self.index, pc, register).rep().ok().flatten()).collect()
        });
        Some(EdgeGuard { check, reps })
    }

    /// The direct call at `pc`: the callee's declaration, what it defines as its result (`answer`), and each receiver and
    /// argument with the `Passable` its word may leave under (planned here, from the solve). A construction's receiver is
    /// the record it makes, allocated here. `None` where the row decodes no call site, or a tail return (the driver's).
    fn direct_call(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        callee: u32,
        answer: Answer,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<DirectCall>, Missing> {
        let Some(site) = self.direct_site(instruction, before)? else {
            return Ok(None);
        };
        let constructed = if let Receiver::Allocated = site.receiver {
            Some(self.allocate(pc, site.result)?.record())
        } else {
            None
        };
        let answer = constructed.map_or(answer, |record| Answer::Record(record.word()));
        let (number, signature) = self.module.declared[callee as usize].clone().ok_or(Missing::CalleeNotReached)?;
        let noreturn = self.lowerable_exit(callee)? == BodyExit::NoReturn;
        let receiver = self.receiving(site.receiver, constructed, signature.this, tickets)?;
        let arguments = self.argument_slots(&site, &signature, tickets)?;
        Ok(Some(DirectCall {
            number,
            params: signature.params.clone(),
            returns: signature.returns.clone(),
            return_rep: signature.returned,
            noreturn,
            takes_this: signature.this,
            receiver,
            arguments,
            result: site.result,
            answer,
        }))
    }

    /// The call site a direct call at this row is planned from: the site the row decodes, unless it forwards its arguments
    /// (a refusal) or returns from the frame, which the driver's `instruction` realizes.
    fn direct_site(&self, instruction: WideInstruction, before: &RowFacts) -> Result<Option<Invocation>, Missing> {
        let Some(site) = self.site_at(instruction, before) else {
            return Ok(None);
        };
        if site.forwards {
            return Err(Missing::Forwarding);
        }
        Ok((!site.returns).then_some(site))
    }

    /// The arguments a direct call passes, in its callee's parameter order: each argument register with the representation
    /// its parameter takes and the `Passable` its word may leave under (`passable_at`, by its position in the call).
    fn argument_slots(
        &self,
        site: &Invocation,
        signature: &Signature,
        tickets: &mut ClosedProofs,
    ) -> Result<Vec<Argument>, Missing> {
        let (program, _) = self.module.set.function(self.source);
        let mut passed = Vec::new();
        for (position, register) in site.arguments.registers(&program.method_arguments).enumerate() {
            let passable = self.passable_at(position + 1, register)?;
            passed.push((register, tickets.passable.push(passable)));
        }
        let params = &signature.params[usize::from(signature.this)..];
        let mut arguments = Vec::with_capacity(signature.homes.len());
        for ((&(parameter, _), &rep), _) in signature.homes.iter().zip(&signature.passed).zip(params) {
            let &(register, passable) = passed.get(usize::from(parameter)).ok_or(Missing::UnpassedParameter)?;
            arguments.push(Argument { register, rep, passable });
        }
        Ok(arguments)
    }

    /// The receiver a call passes as `this`, where its callee takes one: the record a construction made, a register's
    /// record, or this function's `this`, each under its `Passable` where it is a record; or the absent word, which names
    /// no record and so carries no proof.
    fn receiving(
        &self,
        receiver: Receiver,
        constructed: Option<AllocatedRecord>,
        takes_this: bool,
        tickets: &mut ClosedProofs,
    ) -> Result<Receiving, Missing> {
        if !takes_this {
            return Ok(Receiving::Absent);
        }
        if let Some(record) = constructed {
            let held = record.held();
            let passable = held_passable(held).ok_or(Missing::Escapes { via: "a constructed receiver", held })?;
            return Ok(Receiving::Record(record.word(), tickets.passable.push(passable)));
        }
        Ok(match receiver {
            Receiver::Register(register) => {
                let passable = self.passable_at(0, register)?;
                Receiving::Register(register, tickets.passable.push(passable))
            }
            Receiver::This { path: None } => {
                self.this.ok_or(Missing::NoThis)?;
                Receiving::This
            }
            Receiver::This { path: Some(_) } | Receiver::Undefined | Receiver::Base | Receiver::Allocated => Receiving::Absent,
        })
    }

    /// The call site `instruction` decodes to under `before`, as its row projects it: a call's site, or a `super(...)`'s.
    fn site_at(&self, instruction: WideInstruction, before: &RowFacts) -> Option<Invocation> {
        let context = self.module.set.context(self.source);
        let unobserved = self.proven(|proofs| proofs.unobserved_return_count(self.source));
        let operation = Operation::<(), ()>::decode_projected(instruction, context, (|| (), ()), unobserved)?
            .projected(Some(before));
        if let Operation::Call(CallOperation::Site(site)) = &operation {
            return Some(*site);
        }
        operation.super_invocation()
    }

    /// The proof that the value of register `register` of the row being defined may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`): the solve's `Passable` for it, a refusal where it has none.
    pub(super) fn passable_at(&self, index: usize, register: Register) -> Result<Passable, Missing> {
        let held = self.proven(|proofs| proofs.lifetime_at(self.index, self.row, register));
        self.proven(|proofs| proofs.passable_at(self.index, self.row, index, register))
            .ok_or(Missing::Escapes { via: "a call argument", held })
    }

    /// How the closed function `callee` leaves, where a call of it lowers. A throw out of it lowers as the throw edge
    /// does, unless the thrown value is one no edge prints (`Thrown::Other`).
    pub(super) fn lowerable_exit(&self, callee: u32) -> Result<BodyExit, Missing> {
        match self.proven(|proofs| proofs.exit_of(callee)).ok_or(Missing::NotReached { function: callee })? {
            BodyExit::Throws(kinds) if kinds.contains(Thrown::Other) => Err(Missing::ThrowOf(Thrown::Other)),
            exit @ (BodyExit::Returns | BodyExit::NoReturn | BodyExit::Throws(_)) => Ok(exit),
        }
    }

    /// The record the row at `pc` makes, where the solve proves one: an empty record's or an array's (`Making`).
    fn making(&mut self, pc: usize) -> Result<Option<Emitted>, Missing> {
        Ok(match self.proven(|proofs| proofs.making_at(self.index, pc)) {
            Some(Making::Record(site)) => Some(self.record(self.proof_of(site))),
            Some(Making::Array(site)) => Some(self.allocate_array(site).map_err(Missing::Storage)?),
            None => None,
        })
    }
}
