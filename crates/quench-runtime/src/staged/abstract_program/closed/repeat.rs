//! A counted loop of a direct procedure can carry its private fields
//! as block parameters. One ordinary execution establishes the access
//! order. Only floating data may vary on subsequent visits.
use super::*;
use crate::staged::{
    Float64, NumericStage, Stage, call_native::MathCall, numeric::Floating, steps::Row as StagedRow,
};
use std::cell::Cell;
use std::ops::ControlFlow;

mod admission;
mod record;
pub(super) use admission::Repeat;
pub(super) use record::Recording;

type Field = (Site, crate::bytecode::Atom);

#[derive(Clone, Copy)]
enum Source {
    Input(usize),
    Result(usize),
    Literal(u64),
}

type Expression = Floating<Source>;

impl Source {
    fn read<S: NumericStage>(
        self,
        stage: &mut S,
        inputs: &[S::Word],
        results: &[Float64<S::Word>],
    ) -> Float64<S::Word> {
        match self {
            Self::Input(i) => Float64::of_row(stage.f64_from_bits(inputs[i])),
            Self::Result(i) => results[i],
            Self::Literal(bits) => Float64::constant(stage, f64::from_bits(bits)),
        }
    }
}

struct Carry {
    field: Field,
    initial: u64,
    next: Source,
    result: Cell<u64>,
}

pub(super) struct Cycle {
    fields: Vec<Carry>,
    expressions: Vec<Expression>,
    count: usize,
}

impl Cycle {
    pub(super) fn shape(&self) -> (usize, usize) {
        const BODY_AND_EXIT: usize = 2;
        (BODY_AND_EXIT, self.fields.len() + 1)
    }

    #[cold]
    pub(super) fn initial<S: Stage>(&self, stage: &mut S) -> Vec<S::Word> {
        self.fields
            .iter()
            .map(|c| c.initial)
            .chain([self.count as u64])
            .map(|bits| stage.constant(bits))
            .collect()
    }

    #[cold]
    pub(super) fn block<S: NumericStage>(
        &self,
        stage: &mut S,
        index: usize,
        mut inputs: Vec<S::Word>,
    ) -> Option<super::scalar::Exit<S::Word, S::Cond>> {
        let count = inputs.pop()?;
        if index != 0 {
            // These private cells live through synchronous evaluation. No
            // address belongs to the published program or guest heap.
            for (carry, value) in self.fields.iter().zip(inputs) {
                let base = stage.constant(carry.result.as_ptr() as u64);
                stage.store_u64(
                    crate::staged::region::Region::Frame.mutable(),
                    base,
                    0,
                    value,
                );
            }
            return Some(ControlFlow::Break(stage.constant(1)));
        }
        let mut results = Vec::with_capacity(self.expressions.len());
        for expression in &self.expressions {
            let row = expression.map(|input| input.read(stage, &inputs, &results));
            results.push(row.run(stage, (), &mut ()));
        }
        let mut next = Vec::with_capacity(inputs.len() + 1);
        for field in &self.fields {
            let value = field.next.read(stage, &inputs, &results);
            next.push(stage.box_float(value));
        }
        next.push(stage.add_imm(count, u64::MAX));
        Some(ControlFlow::Continue((
            Some(stage.ugt_imm(count, 1u64)),
            0,
            next,
        )))
    }
}
