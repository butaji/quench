//! The calls a function's rows decode, realized as direct calls of closed functions and as constructions.
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::{Definer, Signature, solved};
use quench_layers::engine::closed::{Binding, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::{Effect, Snapshot};
use quench_runtime::staged::exits::Exits;
use quench_runtime::staged::call_native::ResultHome;
use quench_runtime::staged::{Invocation, Receiver};

impl Definer<'_, '_, '_> {
    /// Bind imports and argument homes before the staged invocation runs.
    pub(super) fn binding(
        &mut self,
        pc: usize,
        instruction: quench_runtime::bytecode::WideInstruction,
        before: &Snapshot,
    ) -> Result<Option<Binding>, Missing> {
        let Some(effect @ (Effect::Line | Effect::Direct(_) | Effect::Clock | Effect::Callee(_))) = before.effect else {
            return Ok(None);
        };
        use quench_runtime::staged::{CallOperation, Operation};
        let row = Operation::<(), ()>::decode_projected(instruction, self.module.context, ((), ()), true)
            .ok_or(Missing::UnresolvedCallee)?;
        let Operation::Call(CallOperation::Site(site)) = row.projected(Some(before)) else {
            return Ok(None);
        };
        if site.forwards {
            return Err(Missing::Forwarding);
        }
        let arguments = site.arguments.registers(&self.module.program.method_arguments);
        match effect {
            Effect::Line => self.line(site, arguments, before).map(Some),
            Effect::Direct(body) => self.direct(pc, site, body, arguments, before).map(Some),
            Effect::Clock => Ok(Some(Binding::new(site, self.target(Edge::TimeValue), Vec::new(), ResultHome::Returned(Some(Rep::Float64))))),
            _ => Err(Missing::AmbiguousCallee),
        }
    }

    /// A direct call of the closed function `callee`, its arguments passed by its signature.
    fn direct(
        &mut self,
        pc: usize,
        site: Invocation,
        callee: u32,
        arguments: impl Iterator<Item = Register> + Clone,
        before: &Snapshot,
    ) -> Result<Binding, Missing> {
        let exits = self.lowerable_exits(callee)?;
        let (declared, signature) = self.module.declared[callee as usize]
            .as_ref()
            .ok_or(Missing::CalleeNotReached)?;
        let constructed = match site.receiver {
            Receiver::Allocated => Some(self.allocate(pc, site.result)?),
            _ => None,
        };
        let passed = self.pass(signature, (site.receiver, constructed), arguments, before)?;
        let abi = self.module.abi(signature);
        let reference = super::super::module::import(self.builder, *declared, abi);
        let home = match (exits.normal, constructed) {
            (None, _) => ResultHome::Diverges,
            (_, Some(record)) => ResultHome::Receiver(record, Rep::Word),
            _ => ResultHome::Returned(signature.returned.filter(|rep| super::super::homes::machine(*rep).is_some())),
        };
        Ok(Binding::new(site, reference, passed, home))
    }

    /// The exits of the closed function `callee` a call of it lowers with. A callee that may throw out of itself is
    /// refused: its throw is exception flow the image does not lower.
    fn lowerable_exits(&self, callee: u32) -> Result<Exits, Missing> {
        let exits = solved(self.module, callee)?.exits;
        match exits.abrupt {
            Some(_) => Err(Missing::Throw),
            None => Ok(exits),
        }
    }

    fn pass(
        &mut self,
        signature: &Signature,
        (receiver, constructed): (Receiver, Option<ir::Value>),
        arguments: impl Iterator<Item = Register> + Clone,
        before: &Snapshot,
    ) -> Result<Vec<ir::Value>, Missing> {
        let mut passed = Vec::with_capacity(signature.params.len());
        if signature.this {
            let this = match (receiver, constructed) {
                (_, Some(record)) => record,
                (Receiver::Register(register), _) => {
                    self.operand(Operand::register(register), Rep::Word, before)?
                }
                (Receiver::This { path: None }, _) => {
                    self.this.ok_or(Missing::NoThis)?
                }
                _ => code::absent(self.builder, quench_runtime::staged::closed_numbers::Absent::Undefined),
            };
            passed.push(this);
        }
        let params = &signature.params[usize::from(signature.this)..];
        for ((&(parameter, _), &rep), &ty) in
            signature.homes.iter().zip(&signature.passed).zip(params)
        {
            let argument = arguments
                .clone()
                .nth(usize::from(parameter))
                .ok_or(Missing::UnpassedParameter)?;
            let value = self.operand(Operand::register(argument), rep, before)?;
            debug_assert_eq!(self.builder.func().dfg.value_type(value), ty);
            passed.push(value);
        }
        Ok(passed)
    }
}
