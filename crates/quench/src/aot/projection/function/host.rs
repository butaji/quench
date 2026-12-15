//! The host and edge calls of a function's rows: a string operand's value, the host values the build holds whole,
//! and the calls the support object's edges serve (`Edge`).
use super::super::homes;
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{Binding, Rep};
use quench_layers::engine::closed_code::{self as code, ir};

use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::abstract_frame::{Effect, Snapshot, TextPart};
use quench_runtime::staged::abstract_host::Input;

impl Definer<'_, '_, '_> {
    /// Bind the edge the row proved, with operands in their proven representations.
    pub(super) fn host_value(
        &mut self,
        before: &Snapshot,
    ) -> Result<Option<(ir::Value, Rep)>, Missing> {
        match before.effect {
            Some(Effect::Input(input)) => self.input(input, before),
            Some(Effect::TextNumber(source)) => {
                let word = self.operand(source, Rep::Word, before)?;
                Ok(Some((self.edge(Edge::StringNumber, &[word])[0], Rep::Float64)))
            }
            Some(Effect::Concatenate(parts)) => {
                self.edge(Edge::TextBegin, &[]);
                for part in parts {
                    let (edge, value) = match part {
                        TextPart::Text(op) => (Edge::TextString, self.operand(op, Rep::Word, before)?),
                        TextPart::Number(op) => (Edge::TextNumber, self.operand(op, Rep::Float64, before)?),
                    };
                    self.edge(edge, &[value]);
                }
                Ok(Some((self.edge(Edge::TextValue, &[])[0], Rep::Word)))
            }
            _ => Ok(None),
        }
    }

    fn input(
        &mut self,
        input: Input,
        before: &Snapshot,
    ) -> Result<Option<(ir::Value, Rep)>, Missing> {
        let index = match input {
            Input::Count => return Ok(Some((self.edge(Edge::ArgumentCount, &[])[0], Rep::Int32))),
            Input::Argument(index) => self.operand(index, Rep::Float64, before)?,
            Input::FixedArgument(index) => code::number(self.builder, f64::from(index)),
        };
        Ok(Some((self.edge(Edge::ArgumentString, &[index])[0], Rep::Word)))
    }

    /// A line whose host row has admitted every argument.
    pub(super) fn line(
        &mut self,
        site: quench_runtime::staged::Invocation,
        arguments: impl Iterator<Item = Register>,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<Binding, Missing> {
        let mut values = Vec::new();
        for argument in arguments {
            let rep = self.signature.reps[usize::from(argument)].at(before.slots[usize::from(argument)]);
            match rep {
                Some(Rep::Int32) => {
                    let value = self.operand(Operand::register(argument), Rep::Int32, before)?;
                    let wide = code::sign_extended(self.builder, value);
                    values.push((self.target(Edge::LineInteger), wide));
                }
                Some(Rep::Float64) => {
                    let value = self.operand(Operand::register(argument), Rep::Float64, before)?;
                    values.push((self.target(Edge::LineNumber), value));
                }
                Some(Rep::Word) if homes::text_word(before.slots[usize::from(argument)].ty) => {
                    let value = self.operand(Operand::register(argument), Rep::Word, before)?;
                    values.push((self.target(Edge::LineString), value));
                }
                other => return Err(Missing::LineOutput(other)),
            }
        }
        Ok(Binding::line(site, values, self.target(Edge::LineSpace), self.target(Edge::LineEnd)))
    }

    pub(super) fn target(&mut self, edge: Edge) -> ir::FuncRef {
        super::super::module::import(self.builder, edge as u32, self.module.edge_abi(edge))
    }

    /// Calls the support object's `edge` with `arguments`: its results.
    pub(super) fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        self.module.call_edge(self.builder, edge, arguments)
    }
}
