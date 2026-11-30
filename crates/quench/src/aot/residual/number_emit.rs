//! The Number operations of a residual function (`emit`) as the staged rows emit them: the operation
//! the one decode names (`ops::number`, `ops::inc_dec`), with the facts the kinds decide, run on the
//! `Emit` stage over the closed frame (`engine::closed::number`). The residual keeps only where each
//! register lives (its variable of its kind's rank); the meaning is the row's, so no operator is
//! written here (Futamura's first projection of the one definition).
use super::emit::{Emitter, Held};
use super::kinds::{RANK_INT32, RANK_NUMBER};
use quench_layers::engine::closed::{self, Homes, Rep};
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::cranelift_codegen::ir;
use quench_runtime::cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::{Domain, NumberOperation};
use quench_runtime::vm::operations::NumberRelation;

/// A row's operands, read where the residual keeps them before it runs, and the value it defines.
struct Operands {
    read: Vec<(Operand, ir::Value, Domain)>,
}

/// The representation a Number domain is held in.
fn rep(domain: Domain) -> Rep {
    match domain { Domain::Int32 => Rep::Int32, Domain::Float64 => Rep::Float64 }
}

impl Homes for Operands {
    fn fact(&self, register: Register) -> Rep {
        self.read.iter().find(|(read, ..)| *read == Operand::register(register)).map_or(Rep::Static, |(.., domain)| rep(*domain))
    }
    fn read(&mut self, _builder: &mut FunctionBuilder<'_>, operand: Operand) -> Option<(ir::Value, Rep)> {
        self.read.iter().find(|(read, ..)| *read == operand).map(|(_, value, domain)| (*value, rep(*domain)))
    }
    /// A relation defines no register: its word is the caller's condition.
    fn write(&mut self, _builder: &mut FunctionBuilder<'_>, _register: Register, _value: ir::Value, _rep: Rep) {}
    fn copy(&mut self, _builder: &mut FunctionBuilder<'_>, _destination: Register, _source: Register) -> Option<ir::Value> { None }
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
    /// The condition of the relation `operator` names (`NumberRelation::from_operator`, the row's own table)
    /// between two numbers, by the staged relation row in the narrowest domain both hold.
    pub(super) fn relation(&mut self, operator: u32, (left, right): ((Operand, Held), (Operand, Held))) -> Result<ir::Value, String> {
        let relation = NumberRelation::from_operator(operator).ok_or("a comparison no Number relation names")?;
        let (Held::Number(a, ra), Held::Number(c, rc)) = (left.1, right.1) else { return Err("a relation of non-numbers".into()) };
        let domain = if ra == RANK_INT32 && rc == RANK_INT32 { Domain::Int32 } else { Domain::Float64 };
        let read = vec![(left.0, a, self::domain(ra).ok_or("a rankless number")?), (right.0, c, self::domain(rc).ok_or("a rankless number")?)];
        let operation = NumberOperation::Relation { left: left.0, right: right.0, relation, domain };
        self.run_row(operation, read)
    }

    /// Runs `operation`'s row over operands `read`: its word.
    fn run_row(&mut self, operation: NumberOperation, read: Vec<(Operand, ir::Value, Domain)>) -> Result<ir::Value, String> {
        let mut homes = Operands { read };
        closed::number(self.b, &mut homes, operation).map_err(|_| "a Number row that leaves residue on its facts".into())
    }
}
