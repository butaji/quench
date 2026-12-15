//! The host values the build holds whole, and the calls the support object's edges serve (`Edge`). A host row's text
//! (a line of output, a number's text, a concatenation) is the closed frame's, which calls its edges through
//! `RowEdges` (`quench_layers::engine::closed::EdgeEmitter`), so the lowering keeps only the input reads here.
use super::super::module::{Edge, Image};
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{EdgeEmitter, Rep};
use quench_layers::engine::closed_code::frontend::Builder;
use quench_layers::engine::closed_code::{self as code, ir};

use quench_runtime::staged::proofs::{Host, Input, RowFacts};

/// The support edges of the row being defined: each is called under the row's handler where it may throw
/// (`Image::call_edge_at`). The closed frame reaches them by `EdgeEmitter`, which the row's `emit` hands it.
pub(super) struct RowEdges<'a> {
    pub(super) image: &'a Image,
    pub(super) catching: Option<ir::Block>,
}

impl EdgeEmitter for RowEdges<'_> {
    fn emit_edge(
        &self,
        builder: &mut Builder<'_>,
        edge: quench_facts::host_edges::HostEdge,
        arguments: &[ir::Value],
    ) -> Vec<ir::Value> {
        self.image.call_edge_at(builder, edge, arguments, self.catching)
    }
}

impl Definer<'_, '_, '_> {
    /// Bind the input the row at `pc` proved, if it proved one (`Proofs::host_at`): the other host rows are the closed
    /// frame's, which answers them by its edges.
    pub(super) fn host_value(
        &mut self,
        pc: usize,
        before: &RowFacts,
    ) -> Result<Option<(ir::Value, Rep)>, Missing> {
        match self.proven(|proofs| proofs.host_at(self.index, pc)) {
            Host::Input(input) => self.input(input, before),
            Host::TextNumber(_) | Host::Concatenate(_) | Host::Other => Ok(None),
        }
    }

    /// The text host row at `pc` the closed frame answers by its edges (`ClosedPlans::text`), if it is one.
    pub(super) fn text_host(&self, pc: usize) -> Option<Host> {
        self.proven(|proofs| match proofs.host_at(self.index, pc) {
            host @ (Host::TextNumber(_) | Host::Concatenate(_)) => Some(host),
            Host::Input(_) | Host::Other => None,
        })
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
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<bool, Missing> {
        for (at, argument) in arguments.enumerate() {
            if at > 0 {
                self.edge(Edge::LineSpace, &[]);
            }
            let rep = self.signature.reps[argument.index()].at(before.slots[argument.index()]);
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
                Some(Rep::Word) if homes::text_word(before.slots[argument.index()].ty) => {
                    let value = self.operand(Operand::register(argument), Rep::Word, before)?;
                    self.edge(Edge::LineString, &[value]);
                }
                other => return Err(Missing::LineOutput(other)),
            }
        }
        self.edge(Edge::LineEnd, &[]);
        Ok(true)
    }

    /// Calls the support object's `edge` with `arguments`: its results.
    pub(super) fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        self.module.image.call_edge_at(self.builder, edge, arguments, self.catching)
    }
}
