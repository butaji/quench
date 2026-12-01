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
#[allow(unused_imports)]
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
        match (op, left) {
            (NodeOp::Arith(NumberArithmetic::Add), _) => Self::Add,
            (NodeOp::Arith(NumberArithmetic::Multiply), _) => Self::Multiply,
            (NodeOp::Arith(NumberArithmetic::Subtract), true) => Self::Subtract,
            (NodeOp::Arith(NumberArithmetic::Subtract), false) => Self::SubtractFrom,
            (NodeOp::Arith(NumberArithmetic::Divide), true) => Self::Divide,
            (NodeOp::Arith(NumberArithmetic::Divide), false) => Self::DivideInto,
            (NodeOp::Bits(op), left) => Self::Bits {
                op,
                reversed: !left,
            },
            (NodeOp::Load { .. } | NodeOp::Iota { .. } | NodeOp::Cmp(_), _) => {
                unreachable!("a recurrence's nodes are arithmetic or bitwise")
            }
        }
    }

    #[inline(always)]
    pub(crate) fn apply(self, v: f64, x: f64) -> f64 {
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
            } => apply(NodeOp::Bits(op), v, x),
            Self::Bits { op, reversed: true } => apply(NodeOp::Bits(op), x, v),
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

/// Whether node `id`'s whole column is read: by a store or a side node.
fn read_as_column(shape: &Shape, side: &[u16], id: u16) -> bool {
    let read = Arg::Col(id);
    shape.stores.iter().any(|store| store.value == read)
        || side.iter().any(|&n| {
            shape.nodes[usize::from(n)].a == read || shape.nodes[usize::from(n)].b == read
        })
}

/// Whether node `id`'s column is read by a store, a side node or a written register's final
/// value.
pub(crate) fn read_later(shape: &Shape, side: &[u16], id: u16) -> bool {
    read_as_column(shape, side, id) || shape.temps.iter().any(|&(_, arg)| arg == Arg::Col(id))
}

/// The nodes of the scalar pass that no recurrence's next value reads, directly or through
/// other nodes, and that read no recurrence directly: they run as columns after the pass.
fn feeds_none(shape: &Shape) -> Vec<u16> {
    let needed = recurrence_inputs(shape);
    let mut side: Vec<u16> = Vec::new();
    for &id in &shape.seq {
        let node = shape.nodes[usize::from(id)];
        let column = |arg: Arg| match arg {
            Arg::Phi(_) => false,
            Arg::Col(m) => {
                !shape.nodes[usize::from(m)].seq || needed[usize::from(m)] || side.contains(&m)
            }
            _ => true,
        };
        if !needed[usize::from(id)] && column(node.a) && column(node.b) {
            side.push(id);
        }
    }
    side
}

/// Which nodes a recurrence's next value reads, directly or through other sequential nodes
/// (`feeds_none`).
fn recurrence_inputs(shape: &Shape) -> Vec<bool> {
    let mut needed = vec![false; shape.nodes.len()];
    let mut work: Vec<u16> = shape
        .phis
        .iter()
        .filter_map(|&(_, arg)| if let Arg::Col(n) = arg { Some(n) } else { None })
        .collect();
    while let Some(n) = work.pop() {
        let node = shape.nodes[usize::from(n)];
        if !node.seq || std::mem::replace(&mut needed[usize::from(n)], true) {
            continue;
        }
        work.extend(
            [node.a, node.b]
                .into_iter()
                .filter_map(|arg| if let Arg::Col(m) = arg { Some(m) } else { None }),
        );
    }
    needed
}

/// Whether `arg` is the recurrence or a value computed from it this iteration.
fn recurrent(shape: &Shape, arg: Arg) -> bool {
    match arg {
        Arg::Phi(_) => true,
        Arg::Col(n) => shape.nodes[usize::from(n)].seq,
        _ => false,
    }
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
        if shape
            .seq
            .iter()
            .any(|&n| matches!(shape.nodes[usize::from(n)].op, NodeOp::Cmp(_)))
        {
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

    /// The pass's name, for the kernel trace.
    pub(crate) fn name(&self) -> &'static str {
        match &self.pass {
            Pass::None => "kernel (no recurrence)",
            Pass::Fold(fold) if fold.int32 => "kernel (int32 fold)",
            Pass::Fold(_) => "kernel (fold)",
            Pass::Chain(chain) if chain.masks => "kernel (mask chain)",
            Pass::Chain(chain) if chain.int32 => "kernel (int32 chain)",
            Pass::Chain(chain) if chain.wrap => "kernel (integer chain)",
            Pass::Chain(_) => "kernel (chain)",
            Pass::Machine(_) => "kernel (machine)",
        }
    }
    /// Whether the pass interprets its recurrences per iteration (`Machine`) rather than
    /// running them as fused or chained loops.
    pub(crate) fn interprets(&self) -> bool {
        matches!(self.pass, Pass::Machine(_))
    }
    pub(crate) fn beats_rows(&self) -> bool {
        const MAX_CHEAP_LINKS: usize = 3;
        match &self.pass {
            Pass::None => true,
            Pass::Fold(fold) => {
                matches!(fold.operand, Arg::Scalar(_))
                    || fold.words.is_some()
                    || fold.exact.is_some()
            }
            Pass::Chain(chain) => {
                (chain.int32 || chain.masks || chain.wrap) && chain.links.len() <= MAX_CHEAP_LINKS
            }
            Pass::Machine(_) => false,
        }
    } // fewer instructions than a tier's rows: no recurrence, a fold of a loop-invariant operand, of int32 induction words or exact on integers, or an integer chain of at most `MAX_CHEAP_LINKS` links; a float fold or chain over a per-iteration column, or a longer chain, costs more (v_int_to_double 224 against the stencil rows' 22, v_obj_literal's 7-link chain 61 against 16)
    pub(crate) fn word_fold(&self) -> bool {
        matches!(&self.pass, Pass::Fold(fold) if fold.exact.is_some())
    } // the exact fold sums integer words
    pub(crate) fn closed_form(&self) -> bool {
        matches!(&self.pass, Pass::Fold(fold) if fold.exact.is_some() || (fold.int32 && (fold.words.is_some() || matches!(fold.operand, Arg::Scalar(_)))))
    } // a chunk in closed form or on integer words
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
        let NodeOp::Arith(op) = node.op else {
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
        let lasts = [first, last].map(|id| {
            shape
                .temps
                .iter()
                .any(|&(_, arg)| arg == Arg::Col(id))
                .then_some(id)
        });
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
        matches!(other, Arg::Col(_) | Arg::Scalar(_))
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
    matches!(node.op, NodeOp::Bits(NumberBitwise::Or))
        && ((node.a == Arg::Col(first) && zero(node.b))
            || (node.b == Arg::Col(first) && zero(node.a)))
}

/// ToInt32 of a Number: the Number itself for an int32 (one conversion and compare).
#[inline(always)]
fn int32_word(x: f64) -> i32 {
    super::run::exact_int32(x).unwrap_or_else(|| quench_runtime::units::to_int32(x))
}
