//! The plans the running instruction's row reads (`ClosedPlans`), planned from the solve's facts at its pc: the host value,
//! the field, element and environment plans, the allocation a literal makes, the Error record's message (`message`), and the
//! call the row realizes (`CallPlan`: a direct call's ABI and its words' `Passable` proofs, or the record a call makes).
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::fields::ElementPlans;
use super::{Definer, Signature};
use quench_facts::thrown::Thrown;
use quench_layers::engine::closed::{
    AllocatedRecord, Answer, Argument, CallPlan, ClosedPlans, ClosedProofs, DirectCall, FieldAt,
    LiteralField, Made, Receiving, StoreAt,
};
use quench_runtime::bytecode::{Atom, ImmediateRole, Register, WideInstruction};
use quench_runtime::staged::lifetime::{Passable, ProofTable, passable as held_passable};
use quench_runtime::staged::proofs::{BodyExit, HeldClass, Making, Property, RowFacts, StaticResult, Target};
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
        let mut passable = ProofTable::<Passable>::default();
        let target = self.proven(|proofs| proofs.target_at(self.index, pc));
        let call_plan = self.call_plan(pc, instruction, before, &target, &mut passable)?;
        let static_result = self.static_result_at(pc, instruction)?;
        let (named, field, store, (element_read, element_store, element_write)) =
            self.property_plans(pc, static_result.is_some(), &mut tickets)?;
        let (made, literal) = self.making(pc, &mut tickets)?;
        let environment = self.environment_plan(
            self.proven(|proofs| proofs.environment_at(self.index, pc)),
            &mut tickets,
        )?;
        let error_message = self.error_message_plan(pc, instruction, &target, &mut tickets)?;
        Ok(ClosedPlans {
            assertion: self.assertion_word(pc)?,
            allocated: made.as_ref().map(Emitted::record),
            literal,
            named,
            slot: environment,
            truncated_sum: self.signature.wraps.proof_at(pc),
            host,
            error_message,
            call_plan,
            field,
            store,
            element_read,
            element_store,
            element_write,
            static_result,
            proofs: tickets,
            passable,
            tagged: self.tagged_result(pc, instruction),
            ..self.row_marks(pc, instruction, &target)
        })
    }

    /// Whether the row at `pc` defines a tagged Number (`ClosedRep::Tagged`): a binary operator whose result register
    /// the solve classes tagged after the row (`HeldClass::Tagged`, `tagged_number`).
    fn tagged_result(&self, pc: usize, instruction: WideInstruction) -> bool {
        instruction.op().immediate_role() == ImmediateRole::BinaryOperator
            && self.proven(|proofs| {
                proofs.register_facts(self.index, pc + 1, instruction.result_register()).class() == Some(HeldClass::Tagged)
            })
    }

    /// The plans of the row at `pc` that come from its position alone: its text, its target's
    /// marks, the emitted call and element flags, and its successors.
    fn row_marks(&self, pc: usize, instruction: WideInstruction, target: &Target) -> ClosedPlans {
        ClosedPlans {
            text: self.text_host(pc),
            clock: matches!(target, Target::Clock),
            line: matches!(target, Target::Line),
            environment: true,
            generic: true,
            call: true,
            unobserved_return_count: self
                .proven(|proofs| proofs.unobserved_return_count(self.source)),
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            ..ClosedPlans::default()
        }
    }

    /// The property plans of the row at `pc`: a named field's, or an element's, with the field's atom
    /// (`Property::Field`, `Property::Element`).
    fn property_plans(
        &mut self,
        pc: usize,
        static_result: bool,
        tickets: &mut ClosedProofs,
    ) -> Result<(Option<Atom>, Option<FieldAt>, Option<StoreAt>, ElementPlans), Missing> {
        let index = self.index;
        let plans = self
            .module
            .world
            .proven(|proofs| match proofs.property_at(index, pc) {
                Some(Property::Field(access)) => {
                    let (field, store) = self.field_plans(pc, static_result, &access, tickets)?;
                    Ok((Some(access.atom()), field, store, (None, None, None)))
                }
                Some(Property::Element(access)) => {
                    let plans = self
                        .element_plans(pc, &access, tickets)
                        .map_err(Missing::Storage)?;
                    Ok((None, None, None, plans))
                }
                None => Ok::<_, Missing>((None, None, None, (None, None, None))),
            })?;
        Ok(plans)
    }

    /// The call the row at `pc` realizes where its target is one the closed row emits: a direct or super call (its callee
    /// and words, `CallPlan::direct`), the record an `Array` or an Error construction makes, or an Error base's `this`
    /// (`CallPlan::made`). Its edge test is the solve's, emitted by the frame in the row.
    fn call_plan(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        target: &Target,
        passable: &mut ProofTable<Passable>,
    ) -> Result<Option<CallPlan>, Missing> {
        let Some((direct, made)) = self.call_target(pc, instruction, before, target, passable)?
        else {
            return Ok(None);
        };
        let edge = match target {
            Target::Direct(_) | Target::Super(_) => {
                self.proven(|proofs| proofs.edge_check_at(self.index, pc))
            }
            Target::Allocated(_)
            | Target::SuperError(_)
            | Target::Among(_)
            | Target::Ambiguous
            | Target::Line
            | Target::Host
            | Target::Clock
            | Target::Unresolved => None,
        };
        Ok(Some(CallPlan { edge, direct, made }))
    }

    /// The direct call and made record of the row's target, or none where the target emits no call here.
    fn call_target(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        target: &Target,
        passable: &mut ProofTable<Passable>,
    ) -> Result<Option<(Option<DirectCall>, Option<Made>)>, Missing> {
        Ok(Some(match target {
            Target::Direct(callee) => (
                self.direct_call(pc, instruction, before, *callee, Answer::Returned, passable)?,
                None,
            ),
            Target::Super(callee) => (
                self.direct_call(pc, instruction, before, *callee, Answer::This, passable)?,
                None,
            ),
            Target::Allocated(site) => (
                None,
                Some(Made::Record(self.allocate_made(*site)?.record().word())),
            ),
            Target::SuperError(_) => {
                self.this.ok_or(Missing::NoThis)?;
                (None, Some(Made::This))
            }
            // A call row whose callee names no one function, or none the facts resolve, refuses; other rows have no call here.
            Target::Among(_) | Target::Ambiguous if self.site_at(instruction, before).is_some() => {
                return Err(Missing::AmbiguousCallee);
            }
            Target::Unresolved if self.site_at(instruction, before).is_some() => {
                return Err(Missing::UnresolvedCallee);
            }
            Target::Among(_)
            | Target::Ambiguous
            | Target::Line
            | Target::Host
            | Target::Clock
            | Target::Unresolved => return Ok(None),
        }))
    }

    /// The static result of the row at `pc`, refused where its representation has none.
    fn static_result_at(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<Option<StaticResult>, Missing> {
        self.proven(|proofs| proofs.static_result(self.module.set, self.index, pc, instruction))
            .map_err(|why| Missing::Representation(why.to_string()))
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
        passable: &mut ProofTable<Passable>,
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
        let (number, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or(Missing::CalleeNotReached)?;
        let noreturn = self.lowerable_exit(callee)? == BodyExit::NoReturn;
        let receiver = self.receiving(site.receiver, constructed, signature.this, passable)?;
        let arguments = self.argument_slots(&site, &signature, passable)?;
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
    fn direct_site(
        &self,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<Option<Invocation>, Missing> {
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
        passable: &mut ProofTable<Passable>,
    ) -> Result<Vec<Argument>, Missing> {
        let (program, _) = self.module.set.function(self.source);
        let mut passed = Vec::new();
        for (position, register) in site
            .arguments
            .registers(&program.method_arguments)
            .enumerate()
        {
            let proof = self.passable_at(position + 1, register)?;
            passed.push((register, passable.push(proof)));
        }
        let params = &signature.params[usize::from(signature.this)..];
        let mut arguments = Vec::with_capacity(signature.homes.len());
        for ((&(parameter, _), &rep), _) in
            signature.homes.iter().zip(&signature.passed).zip(params)
        {
            let &(register, proof) = passed
                .get(usize::from(parameter))
                .ok_or(Missing::UnpassedParameter)?;
            arguments.push(Argument {
                register,
                rep,
                passable: proof,
            });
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
        passable: &mut ProofTable<Passable>,
    ) -> Result<Receiving, Missing> {
        if !takes_this {
            return Ok(Receiving::Absent);
        }
        if let Some(record) = constructed {
            let held = record.held();
            let proof = held_passable(held).ok_or(Missing::Escapes {
                via: "a constructed receiver",
                held,
            })?;
            return Ok(Receiving::Record(record.word(), passable.push(proof)));
        }
        Ok(match receiver {
            Receiver::Register(register) => {
                let proof = self.passable_at(0, register)?;
                Receiving::Register(register, passable.push(proof))
            }
            Receiver::This { path: None } => {
                self.this.ok_or(Missing::NoThis)?;
                Receiving::This
            }
            Receiver::This { path: Some(_) }
            | Receiver::Undefined
            | Receiver::Base
            | Receiver::Allocated => Receiving::Absent,
        })
    }

    /// The call site `instruction` decodes to under `before`, as its row projects it: a call's site, or a `super(...)`'s.
    fn site_at(&self, instruction: WideInstruction, before: &RowFacts) -> Option<Invocation> {
        let context = self.module.set.context(self.source);
        let unobserved = self.proven(|proofs| proofs.unobserved_return_count(self.source));
        let operation =
            Operation::<(), ()>::decode_projected(instruction, context, (|| (), ()), unobserved)?
                .projected(Some(before));
        if let Operation::Call(CallOperation::Site(site)) = &operation {
            return Some(*site);
        }
        operation.super_invocation()
    }

    /// The proof that the value of register `register` of the row being defined may be passed to parameter `index` of the
    /// callee the row calls (index 0 is `this`): the solve's `Passable` for it, a refusal where it has none.
    fn passable_at(&self, index: usize, register: Register) -> Result<Passable, Missing> {
        self.proven(|proofs| proofs.passable_at(self.index, self.row, index, register))
            .map_err(|held| Missing::Escapes {
                via: "a call argument",
                held,
            })
    }

    /// How the closed function `callee` leaves, where a call of it lowers. A throw out of it lowers as the throw edge
    /// does, unless the thrown value is one no edge prints (`Thrown::Other`).
    fn lowerable_exit(&self, callee: u32) -> Result<BodyExit, Missing> {
        match self
            .proven(|proofs| proofs.exit_of(callee))
            .ok_or(Missing::NotReached { function: callee })?
        {
            BodyExit::Throws(kinds) if kinds.contains(Thrown::Other) => {
                Err(Missing::ThrowOf(Thrown::Other))
            }
            exit @ (BodyExit::Returns | BodyExit::NoReturn | BodyExit::Throws(_)) => Ok(exit),
        }
    }

    /// The record the row at `pc` makes, where the solve proves one: an empty record's, a populated literal's or an
    /// array's (`Making`), with the field stores a populated literal makes into its record (`literal_fields`).
    fn making(&mut self, pc: usize, tickets: &mut ClosedProofs) -> Result<(Option<Emitted>, Vec<LiteralField>), Missing> {
        match self.proven(|proofs| proofs.making_at(self.index, pc)) {
            Some(Making::Record(site)) => {
                let record = self.record(self.proof_of(site));
                Ok((Some(record), self.literal_fields(pc, site, tickets)?))
            }
            Some(Making::Array(site)) => {
                let array = self.allocate_array(site).map_err(Missing::Storage)?;
                Ok((Some(array), Vec::new()))
            }
            None => Ok((None, Vec::new())),
        }
    }
}
