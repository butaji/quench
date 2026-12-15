//! The host and edge calls of a function's rows: a string operand's value, the host values the build holds whole,
//! and the calls the support object's edges serve (`Edge`).
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::{self as code, ir};

use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::proofs::{Input, RowFacts, TextPart};
use quench_runtime::staged::closed_numbers::Absent;
use quench_runtime::staged::proofs::Host;

impl Definer<'_, '_, '_> {
    /// Bind the edge the row at `pc` proved, with operands in their proven representations (`Proofs::host_at`).
    pub(super) fn host_value(
        &mut self,
        pc: usize,
        before: &RowFacts,
    ) -> Result<Option<(ir::Value, Rep)>, Missing> {
        match self.proven(|proofs| proofs.host_at(self.index, pc)) {
            Host::Input(input) => self.input(input, before),
            Host::TextNumber(source) => {
                let word = self.operand(source, Rep::Word, before)?;
                Ok(Some((self.edge(Edge::StringNumber, &[word])[0], Rep::Float64)))
            }
            Host::Concatenate(parts) => {
                self.edge(Edge::TextBegin, &[]);
                for part in parts {
                    self.text_part(part, before)?;
                }
                Ok(Some((self.edge(Edge::TextValue, &[])[0], Rep::Word)))
            }
            Host::Other => Ok(None),
        }
    }

    /// Appends one part of a concatenation to the text being built.
    fn text_part(&mut self, part: TextPart, before: &RowFacts) -> Result<(), String> {
        match part {
            TextPart::Text(op) => {
                let value = self.operand(op, Rep::Word, before)?;
                self.edge(Edge::TextString, &[value]);
            }
            TextPart::Number(op) => {
                let value = self.operand(op, Rep::Float64, before)?;
                self.edge(Edge::TextNumber, &[value]);
            }
            TextPart::MaybeNumber(op) => {
                let value = self.operand(op, Rep::MaybeNumber, before)?;
                self.print_maybe(value, (Edge::TextNumber, Edge::TextString));
            }
        }
        Ok(())
    }

    /// Emits the edge of a Number-or-undefined binary64 `value`: `number` with its Number where it holds one, else
    /// `text` with `undefined`'s string word. Both edges take the shape of their argument (a binary64, a string word).
    fn print_maybe(&mut self, value: ir::Value, (number, text): (Edge, Edge)) {
        let present = code::maybe_present(self.builder, value);
        let holds = self.builder.create_block();
        let absent = code::cold_block(self.builder);
        let join = self.builder.create_block();
        code::branch(self.builder, present, holds, absent);
        self.builder.switch_to_block(holds);
        let as_number = code::maybe_number(self.builder, value);
        self.edge(number, &[as_number]);
        code::jump(self.builder, join, &[]);
        self.builder.switch_to_block(absent);
        let undefined = code::absent(self.builder, Absent::Undefined);
        self.edge(text, &[undefined]);
        code::jump(self.builder, join, &[]);
        self.builder.switch_to_block(join);
    }

    fn input(
        &mut self,
        input: Input,
        before: &RowFacts,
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
        arguments: impl Iterator<Item = Register>,
        pc: usize,
        before: &quench_runtime::staged::proofs::RowFacts,
    ) -> Result<bool, Missing> {
        for (at, argument) in arguments.enumerate() {
            if at > 0 {
                self.edge(Edge::LineSpace, &[]);
            }
            let class = self.proven(|proofs| proofs.held_class(self.index, pc, argument));
            let rep = class.and_then(|class| self.signature.reps[usize::from(argument)].at(class));
            match rep {
                Some(Rep::Int32) => {
                    let value = self.operand(Operand::register(argument), Rep::Int32, before)?;
                    let wide = code::sign_extended(self.builder, value);
                    self.edge(Edge::LineInteger, &[wide]);
                }
                Some(Rep::Float64) => {
                    let value = self.operand(Operand::register(argument), Rep::Float64, before)?;
                    self.edge(Edge::LineNumber, &[value]);
                }
                Some(Rep::MaybeNumber) => {
                    let value = self.operand(Operand::register(argument), Rep::MaybeNumber, before)?;
                    self.print_maybe(value, (Edge::LineNumber, Edge::LineString));
                }
                Some(Rep::Word) if self.proven(|proofs| proofs.text_at(self.index, pc, argument)) => {
                    let value = self.operand(Operand::register(argument), Rep::Word, before)?;
                    self.edge(Edge::LineString, &[value]);
                }
                other => return Err(Missing::LineOutput(other)),
            }
        }
        self.edge(Edge::LineEnd, &[]);
        Ok(true)
    }

    /// Calls the support object's `edge` with `arguments`: its results. Under the handler of the row's try, where it
    /// may throw (`Definer::catching`).
    pub(super) fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        self.module.image.call_edge_at(self.builder, edge, arguments, self.catching)
    }
}
