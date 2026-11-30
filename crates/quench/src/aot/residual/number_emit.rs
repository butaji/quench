//! The Number operations of a residual function (`emit`) as the staged rows emit them: the operation
//! the one decode names (`ops::number`, `ops::inc_dec`), with the facts the kinds decide, run on the
//! `Emit` stage over the closed frame (`engine::closed::number`). The residual keeps only where each
//! register lives (its variable of its kind's rank); the meaning is the row's, so no operator is
//! written here (Futamura's first projection of the one definition).
use super::emit::{Emitter, Held};
use super::kinds::{RANK_INT32, RANK_NUMBER};
use quench_layers::engine::closed::{self, Homes};
use quench_runtime::bytecode::Operand;
use quench_runtime::cranelift_codegen::ir;
use quench_runtime::cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::{Domain, NumberOperation};

/// A row's operands, read where the residual keeps them before it runs, and the value it defines.
struct Operands {
    read: Vec<(Operand, ir::Value, Domain)>,
    defined: Option<(ir::Value, Domain)>,
}

impl Homes for Operands {
    fn read(&mut self, _builder: &mut FunctionBuilder<'_>, operand: Operand) -> Option<(ir::Value, Domain)> {
        self.read.iter().find(|(read, ..)| *read == operand).map(|(_, value, domain)| (*value, *domain))
    }
    fn write(&mut self, _builder: &mut FunctionBuilder<'_>, _register: quench_runtime::bytecode::Register, value: ir::Value, domain: Domain) {
        self.defined = Some((value, domain));
    }
}

/// The representation a numeric rank holds its values in.
fn domain(rank: u8) -> Option<Domain> {
    match rank {
        RANK_INT32 => Some(Domain::Int32),
        RANK_NUMBER => Some(Domain::Float64),
        _ => None,
    }
}

impl Emitter<'_, '_> {
    /// The value the staged row of `operation` defines over `operands` (each the operand and its held
    /// value): an error where an operand is no number or the row left residue on these facts.
    pub(super) fn number(&mut self, operation: NumberOperation, operands: &[(Operand, Held)]) -> Result<Held, String> {
        let read = operands.iter().map(|(operand, held)| match held {
            Held::Number(value, rank) => domain(*rank).map(|domain| (*operand, *value, domain)).ok_or("a Number operand of no rank"),
            _ => Err("a Number operand that is no number"),
        }).collect::<Result<Vec<_>, _>>()?;
        let mut homes = Operands { read, defined: None };
        closed::number(self.b, &mut homes, operation).map_err(|_| "a Number row that leaves residue on its facts")?;
        let (value, domain) = homes.defined.ok_or("a Number row that defines no value")?;
        Ok(Held::Number(value, if domain == Domain::Int32 { RANK_INT32 } else { RANK_NUMBER }))
    }
}
