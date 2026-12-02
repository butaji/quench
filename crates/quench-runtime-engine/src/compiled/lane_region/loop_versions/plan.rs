//! The expression an element access's index is made of, and the loop whose entry can prove it
//! (`Lowering::resolve`): a counter below a bound, scaled and added to a base, all of them
//! invariant but the counter.

use super::super::super::facts::{IndexProof, Model, Point};
use super::super::super::operations::NumberArithmetic;
use super::super::int_ranges::IntRanges;
use super::super::*;
use super::{Hoist, Induction, Reach, Term, Version};
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The unit's instructions, the loops of it the region lowers whole, and the operations hoisted out of them.
#[derive(Clone, Copy)]
pub(crate) struct Nest<'a> {
    pub(crate) instructions: &'a [WideInstruction],
    pub(crate) loops: &'a [(usize, usize)],
    pub(crate) hoists: &'a [Hoist],
}

impl Nest<'_> {
    /// The loops that contain `pc`, outermost first.
    pub(crate) fn around(&self, pc: usize) -> Vec<(usize, usize)> {
        let mut around: Vec<(usize, usize)> = self
            .loops
            .iter()
            .copied()
            .filter(|&(header, back)| (header..=back).contains(&pc))
            .collect();
        around.sort_unstable();
        around
    }

    /// Whether no instruction of the loop writes any of `registers`.
    pub(crate) fn unwritten(&self, (header, back): (usize, usize), registers: &[Register]) -> bool {
        self.instructions[header..=back].iter().all(|instruction| {
            !instruction
                .written_registers()
                .any(|written| registers.contains(&written))
        })
    }
}

/// An element access whose index reads as `base + counter * scale`, before the loop that proves it is chosen.
pub(crate) struct Shape {
    pc: usize,
    array: Register,
    /// The addition that forms the index, where the index is a sum.
    add: Option<usize>,
    counter: Register,
    /// The counter's bound, where the index is a counter below one (`None` for a ranged index).
    bound: Option<Register>,
    /// The counter's least value.
    low: i64,
    /// The highest index of a ranged index (`None` for a counter below a bound).
    ceiling: Option<i64>,
    base: Option<Operand>,
    /// The scale and the PC of the product it multiplies the counter in.
    scale: Option<(Operand, usize)>,
}

/// An access proved by the entry of a loop: that proof, the addition it bounds the sum of, and the
/// product it makes an induction of.
pub(crate) struct Resolved {
    pub(crate) version: Version,
    pub(crate) add: Option<usize>,
    pub(crate) induction: Option<Induction>,
}

/// The counter an operand of an index's sum counts: its bound and the scale it is multiplied by.
struct Counted {
    operand: Register,
    counter: Register,
    bound: Register,
    scale: Option<(Operand, usize)>,
}

/// The array and index registers of an element access.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
fn access_registers(access: WideInstruction) -> Option<(Register, Register)> {
    if matches!(
        crate::compiled::performed(access),
        Some(quench_runtime::staged::Operation::ElementRead { .. })
    ) {
        Some((
            access.operand_b().register_index()?,
            access.operand_c().register_index()?,
        ))
    } else if matches!(
        crate::compiled::performed(access),
        Some(quench_runtime::staged::Operation::ElementWrite { .. })
    ) {
        Some((access.register_b(), access.register_c()))
    } else {
        None
    }
}

/// The Number arithmetic `instruction` is, where it is a plain binary one.
// HAND-WRITTEN [Meaning NumericBinary]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn arithmetic_of(instruction: WideInstruction) -> Option<NumberArithmetic> {
    (quench_runtime::staged::meaning::means(
        instruction,
        quench_runtime::staged::meaning::Meaning::NumericBinary,
    ) && !instruction.returns_from_frame()
        && instruction.result_flags() == 0)
        .then(|| {
            NumberArithmetic::from_js_instruction(instruction.op(), instruction.binary_operator())
        })
        .flatten()
}

impl Lowering<'_, '_> {
    /// The expression the index of the access at `pc` is made of, where `proof` leaves it to its loop's
    /// entry (`IndexProof::Versioned`) or it is a sum of a counter below a bound (`counted`).
    pub(crate) fn shape(
        &self,
        instructions: &[WideInstruction],
        pc: usize,
        point: &Point,
        proof: IndexProof,
    ) -> Option<Shape> {
        let (array, index) = access_registers(instructions[pc])?;
        match proof {
            IndexProof::Proven => None,
            IndexProof::Versioned { bound, .. } => Some(Shape {
                pc,
                array,
                add: None,
                counter: index,
                bound: Some(bound),
                low: point.int_range(index)?.min,
                ceiling: None,
                base: None,
                scale: None,
            }),
            IndexProof::Ranged { max, .. } => Some(Shape {
                pc,
                array,
                add: None,
                counter: index,
                bound: None,
                low: 0,
                ceiling: Some(max),
                base: None,
                scale: None,
            }),
            IndexProof::Check => self.sum_shape(instructions, pc, point, (array, index)),
        }
    }

    /// The shape of the access at `pc` whose index is the sum, just before it in its block, of a base
    /// and a counter or a product of one.
    fn sum_shape(
        &self,
        instructions: &[WideInstruction],
        pc: usize,
        point: &Point,
        (array, index): (Register, Register),
    ) -> Option<Shape> {
        let add = self.local_definition(instructions, pc, index)?;
        let sum = instructions[add];
        if arithmetic_of(sum)? != NumberArithmetic::Add {
            return None;
        }
        let [left, right] = [sum.operand_b(), sum.operand_c()];
        let (counted, base) =
            [(left, right), (right, left)]
                .into_iter()
                .find_map(|(operand, base)| {
                    self.counted(instructions, add, operand, point)
                        .map(|counted| (counted, base))
                })?;
        let low = point.int_range(counted.counter)?.min;
        let sound = sum_is_sound(instructions, pc, (array, index), (add, base), &counted, low);
        sound.then_some(Shape {
            pc,
            array,
            add: Some(add),
            counter: counted.counter,
            bound: Some(counted.bound),
            low,
            ceiling: None,
            base: Some(base),
            scale: counted.scale,
        })
    }

    /// The counter the sum's `operand` counts: the operand itself below a bound, or a product of one and a scale.
    fn counted(
        &self,
        instructions: &[WideInstruction],
        add: usize,
        operand: Operand,
        point: &Point,
    ) -> Option<Counted> {
        let register = operand.register_index()?;
        if let Some(bound) = point.under_of(register) {
            return Some(Counted {
                operand: register,
                counter: register,
                bound,
                scale: None,
            });
        }
        let multiply = self.local_definition(instructions, add, register)?;
        let product = instructions[multiply];
        if arithmetic_of(product)? != NumberArithmetic::Multiply {
            return None;
        }
        let [left, right] = [product.operand_b(), product.operand_c()];
        [(left, right), (right, left)]
            .into_iter()
            .find_map(|(counted, scale)| {
                let counter = counted.register_index()?;
                Some(Counted {
                    operand: register,
                    counter,
                    bound: point.under_of(counter)?,
                    scale: Some((scale, multiply)),
                })
            })
    }

    /// The PC of the latest write of `register` before `pc`, within `pc`'s block.
    fn local_definition(
        &self,
        instructions: &[WideInstruction],
        pc: usize,
        register: Register,
    ) -> Option<usize> {
        let mut at = pc;
        while at > 0 && self.analysis.blocks[at].is_none() {
            at -= 1;
            if instructions[at]
                .written_registers()
                .any(|written| written == register)
            {
                return Some(at);
            }
        }
        None
    }

    /// The proof of `shape` by the entry of the outermost loop it can be made in, where its array's
    /// view is hoisted a register's.
    pub(crate) fn resolve(
        &self,
        (nest, ranges): (Nest<'_>, &IntRanges),
        model: &Model<'_>,
        shape: &Shape,
    ) -> Option<Resolved> {
        let array = self
            .loop_array(shape.pc, Some(shape.array))
            .filter(|array| matches!(array.source, ArraySource::Register(_)))?;
        let base = match (shape.base, shape.add) {
            (Some(operand), Some(add)) => Some(self.term(nest, add, operand, true)?),
            _ => None,
        };
        let scale = match shape.scale {
            Some((operand, multiply)) => Some(self.term(nest, multiply, operand, false)?),
            None => None,
        };
        let header = self.checking_loop((nest, model, ranges), shape, array, [base, scale])?;
        let induction = shape.scale.zip(scale).and_then(|((_, multiply), scale)| {
            self.induction(nest, ranges, shape.counter, (multiply, scale))
        });
        let reach = reach_of(shape, base, scale)?;
        Some(Resolved {
            version: Version {
                pc: shape.pc,
                header,
                reach,
            },
            add: shape.add,
            induction,
        })
    }

    /// The term `operand` read at `at` is: a constant, the word of the hoisted operation that last wrote its
    /// register (where `hoisted` admits one), or the register's own.
    fn term(&self, nest: Nest<'_>, at: usize, operand: Operand, hoisted: bool) -> Option<Term> {
        if let Some(value) = self.int32_constant(operand) {
            return Some(Term::Constant(value));
        }
        let register = operand.register_index()?;
        let definition = self
            .local_definition(nest.instructions, at, register)
            .filter(|definition| nest.hoists.iter().any(|hoist| hoist.pc == *definition));
        match definition {
            Some(pc) => hoisted.then_some(Term::Hoisted(pc)),
            None => Some(Term::Register(register)),
        }
    }

    /// The header of the outermost loop around `shape`'s access, within its array's loop and the loops
    /// that hoisted its terms, that writes no register it reads, holds each of them an int32 and
    /// has no instruction that may change a length: the array's length on its entering edge is its
    /// length at the access.
    fn checking_loop(
        &self,
        (nest, model, ranges): (Nest<'_>, &Model<'_>, &IntRanges),
        shape: &Shape,
        array: LoopArray,
        terms: [Option<Term>; 2],
    ) -> Option<usize> {
        let terms = terms.into_iter().flatten();
        let registers: Vec<Register> = shape
            .bound
            .into_iter()
            .chain(terms.clone().filter_map(Term::register))
            .collect();
        let floor = terms
            .filter_map(Term::hoisted)
            .filter_map(|pc| nest.hoists.iter().find(|hoist| hoist.pc == pc))
            .map(|hoist| hoist.header)
            .fold(array.header, usize::max);
        nest.around(shape.pc)
            .into_iter()
            .find(|&span| {
                span.0 >= floor
                    && !self.inputs.generic.contains(&span.0)
                    && nest.unwritten(span, &registers)
                    && registers
                        .iter()
                        .all(|register| self.int32_at(span.0, *register))
                    && !(span.0..=span.1).any(|at| {
                        model.disturbs_lengths(at, nest.instructions[at], ranges.numeric_store(at))
                    })
            })
            .map(|(header, _)| header)
    }

    /// Whether every write of `counter` in the span `span` of `nest` steps it by one.
    fn span_steps_by_one(&self, nest: Nest<'_>, span: (usize, usize), counter: Register) -> bool {
        nest.instructions[span.0..=span.1]
            .iter()
            .filter(|instruction| {
                instruction
                    .written_registers()
                    .any(|written| written == counter)
            })
            .all(|instruction| self.steps_by_one(*instruction, counter))
    }

    /// The induction of the product at `multiply` of `counter` and `scale`, where `counter` only steps by
    /// one in the innermost loop that writes it and the product is an index word no hoist already holds.
    fn induction(
        &self,
        nest: Nest<'_>,
        ranges: &IntRanges,
        counter: Register,
        (multiply, scale): (usize, Term),
    ) -> Option<Induction> {
        let indexed = ranges.index_range(multiply).is_some()
            && !nest.hoists.iter().any(|hoist| hoist.pc == multiply)
            && self
                .demand_from(
                    multiply + 1,
                    usize::from(nest.instructions[multiply].result_register()),
                )
                .index_only();
        let span = nest
            .around(multiply)
            .into_iter()
            .rev()
            .find(|&span| !nest.unwritten(span, &[counter]))?;
        let steps = self.span_steps_by_one(nest, span, counter);
        (indexed
            && steps
            && self.int32_at(span.0, counter)
            && scale
                .register()
                .is_none_or(|register| nest.unwritten(span, &[register])))
        .then_some(Induction {
            multiply,
            counter,
            scale,
            span,
        })
    }

    /// Whether `instruction` is `counter++`.
    // HAND-WRITTEN [Operation Number]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    fn steps_by_one(&self, instruction: WideInstruction, counter: Register) -> bool {
        use quench_runtime::staged::{DecodeContext, NumberOperation, Operation};
        instruction.result_flags() == 0
            && matches!(Operation::<ir::Value, EmitProof>::decode(instruction, DecodeContext::of(self.inputs.program)),
                Some(Operation::Number(NumberOperation::IncDec { destination, source, decrement: false, .. }))
                    if destination == counter && source == counter)
    }

    /// Whether the register holds an int32 on entry to the block led by `header`.
    fn int32_at(&self, header: usize, register: Register) -> bool {
        self.analysis
            .facts
            .at(header)
            .and_then(|types| types.get(usize::from(register)))
            .is_some_and(|ty| ty.is_subtype(Type::INT32))
    }

    /// The int32 `operand` is, where it is a constant one.
    pub(crate) fn int32_constant(&self, operand: Operand) -> Option<i32> {
        let value =
            super::super::super::facts::constant_number(&self.inputs.program.constants, operand)?;
        (value == f64::from(value as i32)).then_some(value as i32)
    }
}

/// The reach of a version of `shape`: its ceiling where it has one, else its bound counted over `base` and `scale`.
fn reach_of(shape: &Shape, base: Option<Term>, scale: Option<Term>) -> Option<Reach> {
    match (shape.ceiling, shape.bound) {
        (Some(ceiling), _) => Some(Reach::Ranged { ceiling }),
        (None, Some(bound)) => Some(Reach::Counted {
            bound,
            low: shape.low,
            base,
            scale,
        }),
        (None, None) => None,
    }
}

/// Whether the sum at `pc` of `counted`'s counter, whose elements `array` holds and whose definition is `add`,
/// may take the counted shape: the counter's lower bound `low` is not negative, and neither the array, the
/// counter, the bound nor the base or scale it reads is the one the sum writes.
fn sum_is_sound(
    instructions: &[WideInstruction],
    pc: usize,
    (array, index): (Register, Register),
    (add, base): (usize, Operand),
    counted: &Counted,
    low: i64,
) -> bool {
    let from = counted.scale.map_or(add, |(_, multiply)| multiply);
    let (base_register, scale_register) = (
        base.register_index(),
        counted.scale.and_then(|(scale, _)| scale.register_index()),
    );
    low >= 0
        && counted.counter != index
        && counted.bound != array
        && Some(counted.bound) != base_register
        && [base_register, scale_register]
            .into_iter()
            .flatten()
            .all(|register| register != counted.counter && register != counted.operand)
        && !instructions[from + 1..pc].iter().any(|between| {
            between
                .written_registers()
                .any(|written| written == counted.counter)
        })
}
