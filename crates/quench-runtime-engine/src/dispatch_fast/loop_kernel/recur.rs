//! The scalar pass over a kernel's recurrences (`Recurrence`): the operations that read a
//! value the previous iteration computed, in body order, once per iteration.
//!
//! A kernel runs one recurrence whose cycle is a chain: each operator reads the one before
//! and a column or scalar. A one-operator cycle (`s += x`, `s = (s + x) | 0`) is a fused loop
//! per operator (`Fold`); a longer one runs its links per iteration (`Chain`). Nodes that read
//! the recurrence without feeding it run as columns after the pass. A loop with any other
//! recurrence keeps its own records.
use super::machine::Machine;
use super::run::{CHUNK, apply, arith};
use super::shape::{Arg, NodeOp, Shape};
use crate::ext_traits::*;
use quench_runtime::vm::operations::{
    NumberArithmetic, NumberBitwise, NumberRelation, PartialOrderStage, int32_bitwise_bits,
};

pub(crate) mod chain;
pub(crate) mod fold;
pub(crate) mod fusion;
pub(crate) mod words;

use chain::Chain;
pub use chain::ChainOps1;
use fold::Fold;
pub use fold::FoldOps1;
pub use fusion::FusionOps1;
use fusion::{Fusion, fuse};
use words::Words;
pub use words::WordsOps1;

#[path = "recur/analysis.rs"]
mod analysis;
pub(crate) use analysis::read_later;
use analysis::{feeds_none, read_as_column, recurrent, temp_read};

/// Instructions an iteration of an arithmetic chain costs per link and per element access, the
/// kernel's against a tier's rows (callgrind, navier-stokes `lin_solve`'s 6-link chain over four
/// loads and a store: the kernel 250 Ir an iteration, the b-jit body's rows 545). A row's link is
/// a boxed arithmetic stencil (12 Ir on int32 operands, 32 on binary64), its load an element
/// read (46), its store an element write (96); the kernel's link is one `Code::apply` (23), its
/// load a word of a run (12), its store a word written back (30). The rows' link is counted at
/// its int32 cost, the least it takes.
struct ChainCost {
    link: usize,
    load: usize,
    store: usize,
}

impl ChainCost {
    const KERNEL: Self = Self { link: 23, load: 12, store: 30 };
    const ROWS: Self = Self { link: 12, load: 46, store: 96 };

    const fn of(&self, links: usize, (loads, stores): (usize, usize)) -> usize {
        self.link * links + self.load * loads + self.store * stores
    }
}

/// The inductions of a chunk: each affine slot's value at iteration 0 and its step, and the
/// chunk's first iteration.
#[derive(Clone, Copy)]
pub(crate) struct Iotas<'a> {
    pub(crate) firsts: &'a [i64],
    pub(crate) steps: &'a [i64],
    pub(crate) done: u64,
}

/// The longest chain a kernel runs.
const MAX_LINKS: usize = 24;
/// The cycle length of a fold whose value is truncated to int32 after its one operator (`(s op x) | 0`).
const TRUNCATED_CYCLE: usize = 2;
/// 2^32 and 2^31: the magnitudes of an int32 word's and of a zero-fill shift's binary64 Number.
const WORD_MAGNITUDE: f64 = 4294967296.0;
const INT32_MAGNITUDE: f64 = 2147483648.0;

/// One link of a chain: `v = code(v, x)` with `x` the column (or broadcast scalar) at element
/// offset `operand` of the scratch, the result written at offset `out` (a dump column when no
/// later reader needs it).
#[derive(Clone, Copy)]
struct Link {
    pub code: Code,
    pub operand: u32,
    pub out: u32,
}

/// A link's operator with its operand order: `v op x`, or `x op v` for the reversed forms.
#[derive(Clone, Copy)]
pub(crate) enum Code {
    Add,
    Multiply,
    Subtract,
    SubtractFrom,
    Divide,
    DivideInto,
    Bits { op: NumberBitwise, reversed: bool },
}

#[quench_macros::ext(CodeOps1)]
impl Code {
    pub(crate) fn of(op: NodeOp, left: bool) -> Self {
        use quench_runtime::staged::BinaryClass;
        match (op, left) {
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Add)), _) => Self::Add,
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Multiply)), _) => {
                Self::Multiply
            }
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Subtract)), true) => {
                Self::Subtract
            }
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Subtract)), false) => {
                Self::SubtractFrom
            }
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Divide)), true) => {
                Self::Divide
            }
            (NodeOp::Number(BinaryClass::Arithmetic(NumberArithmetic::Divide)), false) => {
                Self::DivideInto
            }
            (NodeOp::Number(BinaryClass::Bitwise(op)), left) => Self::Bits {
                op,
                reversed: !left,
            },
            (
                NodeOp::Load { .. }
                | NodeOp::Iota { .. }
                | NodeOp::Number(
                    BinaryClass::Relation(_)
                    | BinaryClass::Remainder
                    | BinaryClass::ExactArithmetic(_)
                    | BinaryClass::Other,
                ),
                _,
            ) => {
                unreachable!("a recurrence's nodes are arithmetic or bitwise")
            }
        }
    }

    #[inline(always)]
    pub(crate) fn apply(self, v: f64, x: f64) -> f64 {
        use quench_runtime::staged::BinaryClass;
        match self {
            Self::Add => v + x,
            Self::Multiply => v * x,
            Self::Subtract => v - x,
            Self::SubtractFrom => x - v,
            Self::Divide => v / x,
            Self::DivideInto => x / v,
            Self::Bits {
                op,
                reversed: false,
            } => apply(NodeOp::Number(BinaryClass::Bitwise(op)), v, x),
            Self::Bits { op, reversed: true } => {
                apply(NodeOp::Number(BinaryClass::Bitwise(op)), x, v)
            }
        }
    }
}

enum Pass {
    None,
    Fold(Fold),
    Chain(Chain),
    Machine(Machine),
}

/// A kernel's recurrence pass, and the nodes that read the recurrence without feeding it
/// (`side`, in body order), which run as columns after the pass.
pub struct Recurrence {
    pub pass: Pass,
    pub side: Vec<u16>,
}

#[quench_macros::ext(RecurrenceOps1)]
impl Recurrence {
    pub(crate) fn of(shape: &Shape) -> Option<Self> {
        if shape.phis.is_empty() {
            return Some(Self {
                pass: Pass::None,
                side: Vec::new(),
            });
        }
        // A branch whose condition reads a recurrence has no pass (`if (s < k) s++`).
        if shape.seq.iter().any(|&n| {
            matches!(
                shape.nodes[usize::from(n)].op,
                NodeOp::Number(quench_runtime::staged::BinaryClass::Relation(_))
            )
        }) {
            return None;
        }
        Self::single(shape)
            .or_else(|| {
                let side = feeds_none(shape);
                Some(Self {
                    pass: Pass::Machine(super::machine::Machine::of(shape, &side)?),
                    side,
                })
            })
            .filter(|recurrence| !recurrence.slower_than_records())
    }

    /// Whether the pass runs the body slower than the interpreter's int32 records would, so the
    /// loop keeps them: a machine with bitwise steps, which interprets each through the binary64
    /// operator (shl_shr 83 → 458 Ir per iteration), and a general chain with bitwise links.
    fn slower_than_records(&self) -> bool {
        match &self.pass {
            Pass::Machine(machine) => machine.has_bitwise(),
            // A general chain dispatches each link at about 40 Ir: with a bitwise link it beats
            // the records only where they run a multiply or divide out of line (int_mul 171 →
            // 113, ushr 87 → 149).
            Pass::Chain(chain) if !chain.int32 && !chain.masks && !chain.wrap => {
                chain
                    .links
                    .iter()
                    .any(|link| matches!(link.code, Code::Bits { .. }))
                    && !chain.links.iter().any(|link| {
                        matches!(link.code, Code::Multiply | Code::Divide | Code::DivideInto)
                    })
            }
            _ => false,
        }
    }

    /// Whether the pass interprets its recurrences per iteration (`Machine`) rather than
    /// running them as fused or chained loops.
    pub(crate) fn interprets(&self) -> bool {
        matches!(self.pass, Pass::Machine(_))
    }
    /// Whether the kernel runs the loop in fewer instructions than a tier's rows: no recurrence, a
    /// fold of a loop-invariant operand, of int32 induction words or exact on integers, an integer
    /// chain of at most `MAX_CHEAP_LINKS` links (v_obj_literal's 7-link chain: 90 Ir an iteration
    /// against the rows' 64), or an arithmetic chain whose element accesses outweigh its links
    /// (`ChainCost`).
    pub(crate) const fn beats_rows(&self, shape: &Shape) -> bool {
        const MAX_CHEAP_LINKS: usize = 3;
        match &self.pass {
            Pass::None => true,
            Pass::Fold(fold) => {
                matches!(fold.operand, Arg::Scalar(_))
                    || fold.words.is_some()
                    || fold.exact.is_some()
            }
            Pass::Chain(chain) if chain.int32 || chain.masks || chain.wrap => {
                chain.links.len() <= MAX_CHEAP_LINKS
            }
            Pass::Chain(chain) => {
                let accesses = (shape.loads.len(), shape.stores.len());
                ChainCost::KERNEL.of(chain.links.len(), accesses)
                    < ChainCost::ROWS.of(chain.links.len(), accesses)
            }
            Pass::Machine(_) => false,
        }
    }
    pub(crate) const fn word_fold(&self) -> bool {
        matches!(&self.pass, Pass::Fold(fold) if fold.exact.is_some())
    } // the exact fold sums integer words
    /// The pass of a single recurrence whose cycle is a chain (`cycle`), whose other nodes
    /// read columns only.
    fn single(shape: &Shape) -> Option<Self> {
        let cycle = cycle(shape)?;
        let side: Vec<u16> = shape
            .seq
            .iter()
            .copied()
            .filter(|id| !cycle.contains(id))
            .collect();
        // A side node reads columns only: the recurrence's value before an iteration has none.
        if side.iter().any(|&n| {
            matches!(shape.nodes[usize::from(n)].a, Arg::Phi(_))
                || matches!(shape.nodes[usize::from(n)].b, Arg::Phi(_))
        }) {
            return None;
        }
        let pass = match Self::fold(shape, &cycle, &side) {
            Some(fold) => Pass::Fold(fold),
            None => Pass::Chain(Chain::of(shape, &cycle, &side)?),
        };
        Some(Self { pass, side })
    }

    /// The fold of a cycle that is one arithmetic node, maybe followed by `| 0`.
    fn fold(shape: &Shape, cycle: &[u16], side: &[u16]) -> Option<Fold> {
        let (&first, &last) = (cycle.first()?, cycle.last()?);
        let node = shape.nodes[usize::from(first)];
        let NodeOp::Number(quench_runtime::staged::BinaryClass::Arithmetic(op)) = node.op else {
            return None;
        };
        let (left, operand) = if node.a == Arg::Phi(0) {
            (true, node.b)
        } else {
            (false, node.a)
        };
        let int32 = match cycle.len() {
            1 => false,
            TRUNCATED_CYCLE if is_int32_truncation(shape, first, last) => true,
            _ => return None,
        };
        let outs = [first, last].map(|id| read_as_column(shape, side, id).then_some(id));
        let lasts = [first, last].map(|id| temp_read(shape, id));
        // `(s ± i) | 0` of int32s is the int32 wrapping sum: the binary64 sum of two int32s is
        // exact, and its ToInt32 is that sum modulo 2^32.
        let additive = matches!(op, NumberArithmetic::Add | NumberArithmetic::Subtract)
            && outs == [None, None];
        let (words, exact) = match operand {
            Arg::Col(n) if int32 && additive => (induction_words(shape, side, first, n), None),
            Arg::Col(n) if !int32 && left && additive => (None, Words::of(shape, side, first, n)),
            _ => (None, None),
        };
        Some(Fold {
            op,
            left,
            operand,
            int32,
            outs,
            lasts,
            words,
            exact,
        })
    }

    /// The scratch columns a run needs.
    pub(crate) fn columns(&self, shape: &Shape) -> usize {
        shape.nodes.len()
            + match &self.pass {
                Pass::Chain(chain) => chain.columns(),
                Pass::Machine(machine) => machine.columns(),
                _ => 0,
            }
    }

    /// Side nodes, in body order.
    pub(crate) fn side(&self) -> &[u16] {
        &self.side
    }

    /// The pass over a chunk of `len` iterations: updates `phis`, writes the columns read later.
    /// Whether node `id`'s column is never read: the pass reads it as an induction in a register.
    pub(crate) fn unread_column(&self, id: usize) -> bool {
        match &self.pass {
            Pass::Fold(Fold {
                words: Some((_, n)),
                ..
            }) => usize::from(*n) == id,
            Pass::Fold(Fold {
                exact: Some(words), ..
            }) => words.contains(id),
            Pass::Chain(chain) => chain.fusion.contains(id),
            _ => false,
        }
    }

    pub(crate) fn run(
        &self,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
    ) {
        match &self.pass {
            Pass::None => {}
            Pass::Fold(fold) => run_fold(fold, phis, scalars, scratch, len, iotas),
            Pass::Chain(chain) => run_chain(chain, phis, scalars, scratch, len, iotas),
            Pass::Machine(machine) => machine.run(phis, scalars, scratch, len),
        }
    }
}

/// A fold's pass over a chunk: its words when they apply, else its exact sum, else the fold.
fn run_fold(
    fold: &Fold,
    phis: &mut [f64],
    scalars: &[f64],
    scratch: &mut [f64],
    len: usize,
    iotas: Iotas,
) {
    if let Some((slot, n)) = fold.words {
        if fold.run_words(phis, scratch, len, iotas, slot) {
            return;
        }
        // The words do not apply to this chunk: its iota's column, then the fold.
        let (first, step) = (
            iotas.firsts[usize::from(slot)],
            iotas.steps[usize::from(slot)],
        );
        for (k, out) in scratch[usize::from(n) * CHUNK..][..len]
            .iter_mut()
            .enumerate()
        {
            *out = (first + step * (iotas.done + k as u64) as i64) as f64;
        }
    }
    if let Some(fusion) = &fold.exact {
        if fold.run_exact(fusion, phis, scalars, scratch, len, iotas) {
            return;
        }
        fusion.materialize(scalars, scratch, len, iotas);
    }
    fold.run(phis, scalars, scratch, len)
}

/// A chain's pass over a chunk: its masks or integer pairs when they apply, else the chain.
fn run_chain(
    chain: &Chain,
    phis: &mut [f64],
    scalars: &[f64],
    scratch: &mut [f64],
    len: usize,
    iotas: Iotas,
) {
    if chain.masks {
        return chain.run_masks(phis, scalars, scratch, len, iotas);
    }
    if chain.wrap && chain.run_wrap(phis, scalars, scratch, len, iotas) {
        return;
    }
    // Not this chunk: the fused columns, then the chain.
    chain.fusion.materialize(scalars, scratch, len, iotas);
    chain.run(phis, scalars, scratch, len)
}

/// The affine slot and node of a fold's operand `n` when it is an induction no other node but the
/// fold reads (`Fold::words`): the fold then runs on the induction's words.
fn induction_words(shape: &Shape, side: &[u16], first: u16, n: u16) -> Option<(u8, u16)> {
    let NodeOp::Iota { index } = shape.nodes[usize::from(n)].op else {
        return None;
    };
    let read_elsewhere = read_later(shape, side, n)
        || shape.nodes.iter().enumerate().any(|(id, other)| {
            id != usize::from(first) && (other.a == Arg::Col(n) || other.b == Arg::Col(n))
        });
    (!read_elsewhere).then_some((index, n))
}

/// The nodes from the single recurrence to its value at the iteration's end, in order, where
/// each reads the one before (the first, the recurrence) and otherwise a column or scalar.
fn cycle(shape: &Shape) -> Option<Vec<u16>> {
    let [(_, Arg::Col(last))] = shape.phis.as_slice() else {
        return None;
    };
    let mut cycle = Vec::new();
    let mut at = Arg::Col(*last);
    while let Arg::Col(id) = at {
        let node = shape.nodes[usize::from(id)];
        if !node.seq {
            return None;
        }
        cycle.push(id);
        at = match (recurrent(shape, node.a), recurrent(shape, node.b)) {
            (true, false) => node.a,
            (false, true) => node.b,
            _ => return None,
        };
    }
    let column_or_scalar = |id: &u16| {
        let node = shape.nodes[usize::from(*id)];
        let other = if recurrent(shape, node.a) {
            node.b
        } else {
            node.a
        };
        other.is_column_or_scalar()
    };
    (at == Arg::Phi(0) && cycle.len() <= MAX_LINKS && cycle.iter().all(column_or_scalar)).then(
        || {
            cycle.reverse();
            cycle
        },
    )
}

/// Whether node `last` is `node(first) | c` for a constant `c` whose ToInt32 is zero (`| 0`): the
/// staged bitwise row then yields ToInt32 of `node(first)`.
fn is_int32_truncation(shape: &Shape, first: u16, last: u16) -> bool {
    use quench_runtime::staged::NumericStage;
    let node = shape.nodes[usize::from(last)];
    let zero = |arg: Arg| {
        matches!(arg, Arg::Scalar(s) if shape.scalar_constant(s).is_some_and(|value| {
            let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
            NumericStage::to_int32(&mut stage, value.to_bits(), ()) == Some(0)
        }))
    };
    matches!(
        node.op,
        NodeOp::Number(quench_runtime::staged::BinaryClass::Bitwise(
            NumberBitwise::Or
        ))
    )
        && ((node.a == Arg::Col(first) && zero(node.b))
            || (node.b == Arg::Col(first) && zero(node.a)))
}

/// ToInt32 of a Number: the Number itself for an int32 (one conversion and compare).
#[inline(always)]
fn int32_word(x: f64) -> i32 {
    super::run::safe_int32(x).unwrap_or_else(|| quench_runtime::units::to_int32(x))
}
