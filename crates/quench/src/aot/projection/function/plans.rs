//! The plans the running instruction's row reads (`ClosedPlans`), planned from the solve's facts at its pc: the host value,
//! the field, element and environment plans, the allocation a literal makes, and the Error record's message (`message`).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::{Definer, source_of};
use quench_layers::engine::closed::{Argument, CallPlan, ClosedPlans, ClosedProofs, DirectCall, EdgeGuard, Receiving, Rep};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::{CallOperation, Invocation, Operation, Receiver};
use quench_runtime::staged::proofs::{BodyExit, Making, RowFacts, Target};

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

    /// The plan of the call at `pc` where its target is a direct or super call: the solve's edge test of it, with the
    /// representation each register holds before the call (`EdgeGuard`), and the direct call the closed row realizes
    /// (`CallPlan::direct`). The frame emits the test and the call in the row.
    fn call_plan(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        target: &Target,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<CallPlan>, Missing> {
        let (callee, answers_this) = match target {
            Target::Direct(callee) => (*callee, false),
            Target::Super(callee) => (*callee, true),
            Target::Allocated(_) | Target::SuperError(_) | Target::Among(_) | Target::Ambiguous | Target::Line
            | Target::Clock | Target::Unresolved => return Ok(None),
        };
        let direct = self.direct_call(pc, instruction, before, callee, answers_this, tickets)?;
        let edge = self.proven(|proofs| proofs.edge_check_at(self.index, pc)).map(|check| {
            let registers = self.module.set.record(self.source).registers;
            let reps: Vec<Option<Rep>> = self.proven(|proofs| {
                (0..registers).map(|register| proofs.register_facts(self.index, pc, register).rep().ok().flatten()).collect()
            });
            EdgeGuard { check, reps }
        });
        Ok(Some(CallPlan { edge, direct }))
    }

    /// The direct call at `pc` the closed row realizes: the callee's declaration, and each receiver and argument with the
    /// `Passable` its word may leave under (planned here, from the solve). `None` where the driver keeps the call: a
    /// construction's receiver, a forwarding call, a tail return, or a row that decodes no call site.
    fn direct_call(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        callee: u32,
        answers_this: bool,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<DirectCall>, Missing> {
        let Some(site) = self.site_at(instruction, before) else {
            return Ok(None);
        };
        // A tail return of the call is the driver's (`instruction`), so the site's `returns` is false on this path.
        if site.forwards || site.returns || matches!(site.receiver, Receiver::Allocated) {
            return Ok(None);
        }
        let (number, signature) = self.module.declared[callee as usize].clone().ok_or(Missing::CalleeNotReached)?;
        let noreturn = self.lowerable_exit(callee)? == BodyExit::NoReturn;
        let receiver = if signature.this { self.receiving(site.receiver, tickets)? } else { Receiving::Absent };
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
            answers_this,
        }))
    }

    /// The receiver a call passes as `this`: a register's record under its `Passable`, this function's `this`, or the
    /// absent word (`undefined`, which names no record and so carries no proof).
    fn receiving(&self, receiver: Receiver, tickets: &mut ClosedProofs) -> Result<Receiving, Missing> {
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

    /// The record the row at `pc` makes, where the solve proves one: an empty record's or an array's (`Making`).
    fn making(&mut self, pc: usize) -> Result<Option<Emitted>, Missing> {
        Ok(match self.proven(|proofs| proofs.making_at(self.index, pc)) {
            Some(Making::Record(site)) => Some(self.record(self.proof_of(site))),
            Some(Making::Array(site)) => Some(self.allocate_array(site).map_err(Missing::Storage)?),
            None => None,
        })
    }
}
