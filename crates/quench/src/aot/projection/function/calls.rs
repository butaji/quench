//! The calls a function's rows decode, realized as direct calls of closed functions and as constructions.
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::{Definer, Signature, solved};
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::{Effect, Snapshot};
use quench_runtime::staged::exits::Exits;
use quench_runtime::staged::{Invocation, Receiver};

/// A declared function a call of it is realized by: its declaration, its signature, and its exits.
struct Declared {
    number: u32,
    signature: Signature,
    exits: Exits,
}

impl Definer<'_, '_, '_> {
    /// The call a row decoded, realized: a host edge the build knows, or a direct call of the
    /// one closed function its callee's facts name. Whether control falls into the next instruction.
    pub(super) fn call(
        &mut self,
        pc: usize,
        site: Invocation,
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        if site.forwards {
            return Err(Missing::Forwarding);
        }
        let (program, _) = self.module.set.function(self.source);
        let arguments = site.arguments.registers(&program.method_arguments);
        match before.effect {
            Some(Effect::Line) => self.line(arguments, before),
            Some(Effect::Direct(body)) => self.direct(pc, site, body, arguments, before),
            Some(Effect::Clock) => {
                let value = self.edge(Edge::TimeValue, &[])[0];
                self.complete_call(site, None, Some((value, Rep::Float64)), before)
            }
            // An `Array` construction with a dense length: its record is the storage's, its holes undefined.
            Some(Effect::Allocated(elements)) => {
                let record = self.allocate_array(elements).map_err(Missing::Storage)?;
                self.complete_call(site, Some(record), None, before)
            }
            Some(Effect::Callee(_)) => Err(Missing::AmbiguousCallee),
            _ => Err(Missing::UnresolvedCallee),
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
    ) -> Result<bool, Missing> {
        let exits = self.lowerable_exits(callee)?;
        self.edge_tests(pc)?;
        let (number, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or(Missing::CalleeNotReached)?;
        let declared = Declared { number, signature, exits };
        self.invoke(pc, site, declared, arguments, before)
    }

    /// Refuses a call at `pc` the closed solve tests (`EdgeCheck`). The test raises a TypeError on mismatch,
    /// which no lowered row does, so no test is emitted: the function keeps the interpreter's checks.
    fn edge_tests(&self, pc: usize) -> Result<(), Missing> {
        let solved = solved(self.module, self.index)?;
        match solved.edge_checks.iter().find(|check| check.pc() as usize == pc) {
            Some(check) => Err(Missing::EdgeTest { argument: check.argument() }),
            None => Ok(()),
        }
    }

    /// The call of a declared function, passed by its signature, whose result the call's site takes.
    fn invoke(
        &mut self,
        pc: usize,
        site: Invocation,
        declared: Declared,
        arguments: impl Iterator<Item = Register> + Clone,
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        let Declared { number, signature, exits } = declared;
        let constructed = match site.receiver {
            Receiver::Allocated => Some(self.allocate(pc, site.result)?),
            _ => None,
        };
        let passed = self.pass(&signature, (site.receiver, constructed), arguments, before)?;
        let abi = self.module.image.abi(&signature);
        let reference = super::super::module::import(self.builder, number, abi);
        let results = code::call(self.builder, reference, &passed);
        if exits.normal.is_none() {
            // The callee never returns normally, so nothing after the call runs.
            code::unreachable(self.builder);
            return Ok(false);
        }
        let result = results.first().copied().zip(signature.returned);
        self.complete_call(site, constructed, result, before)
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

    fn complete_call(
        &mut self,
        site: Invocation,
        constructed: Option<ir::Value>,
        returned: Option<(ir::Value, Rep)>,
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        let result = match constructed {
            Some(record) => Some((record, Rep::Word)),
            None => returned,
        };
        if let Some((value, rep)) = result {
            self.write(site.result, value, rep, before)?;
        }
        if site.returns {
            self.ret(site.result, before)?;
            return Ok(false);
        }
        Ok(true)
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
