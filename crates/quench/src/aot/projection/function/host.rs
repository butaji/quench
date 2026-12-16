//! The host values the build holds whole, and the calls the support object's edges serve (`Edge`). A host row's text
//! (a line of output, a number's text, a concatenation) is the closed frame's, which calls its edges through
//! `RowEdges` (`quench_layers::engine::closed::EdgeEmitter`), so the lowering keeps only the input reads here.
use super::super::module::{Edge, Image, import};
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{CallEmitter, Callee, EdgeEmitter, Rep};
use quench_layers::engine::closed_code::Builder;
use quench_layers::engine::closed_code::{self as code, ir};

use quench_facts::thrown::Thrown;
use quench_runtime::staged::proofs::{Host, Input, Raised, RowFacts};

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

impl CallEmitter for RowEdges<'_> {
    /// The call of the declared function `callee`: a call protected by the row's handler where it lies in a try, since the
    /// callee may throw out of itself, which resumes there.
    fn invoke(&self, builder: &mut Builder<'_>, callee: &Callee<'_>, arguments: &[ir::Value]) -> Vec<ir::Value> {
        let abi = self.image.abi_of(callee.params, callee.returns);
        let reference = import(builder, callee.number, abi);
        match self.catching {
            Some(handler) => code::call_protected(builder, reference, arguments, handler),
            None => code::call(builder, reference, arguments),
        }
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
            Host::Raise { raised, thrown } => self.raised(raised, thrown).map(|()| None),
            Host::TextNumber(_) | Host::ParseNumber { .. } | Host::Assert { .. } | Host::Concatenate(_) | Host::Other => {
                Ok(None)
            }
        }
    }

    /// Checks a raise row the closed frame throws (`Host::Raise`): its value must have a kind a throw edge prints, and an
    /// Error record leaves the activation with the throw, so its lifetime must allow it (as a return's does).
    fn raised(&mut self, raised: Raised, thrown: Thrown) -> Result<(), Missing> {
        if thrown.kind().is_none() {
            return Err(Missing::ThrowOf(thrown));
        }
        if let (Raised::Value(register), Thrown::ErrorRecord) = (raised, thrown) {
            self.returnable_at(register)?.spend();
        }
        Ok(())
    }

    /// The text host row at `pc` the closed frame answers by its edges (`ClosedPlans::text`), if it is one.
    pub(super) fn text_host(&self, pc: usize) -> Option<Host> {
        self.proven(|proofs| match proofs.host_at(self.index, pc) {
            host @ (Host::TextNumber(_)
            | Host::ParseNumber { .. }
            | Host::Assert { .. }
            | Host::Concatenate(_)
            | Host::Raise { .. }) => Some(host),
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

    /// Calls the support object's `edge` with `arguments`: its results.
    pub(super) fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        self.module.image.call_edge_at(self.builder, edge, arguments, self.catching)
    }
}
