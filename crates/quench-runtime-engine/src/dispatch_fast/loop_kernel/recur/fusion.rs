//! Column nodes only the chain or fold reads, computed as int32 words (`Fusion`).
use super::*;

/// Column nodes only one pass reads, whose int32 words it computes itself (`eval`): iotas from
/// their inductions (`iotas`: node, affine slot), and bitwise nodes over scalars and columns in
/// node order (`fused`). Their binary64 columns are written only where the pass falls back.
pub(crate) struct Fusion {
    pub iotas: Vec<(u16, u8)>,
    pub fused: Vec<(u16, NumberBitwise, Arg, Arg)>,
}

#[quench_macros::ext(FusionOps1)]
impl Fusion {
    fn contains(&self, id: usize) -> bool {
        self.iotas.iter().any(|&(n, _)| usize::from(n) == id)
            || self.fused.iter().any(|&(n, ..)| usize::from(n) == id)
    }

    /// The binary64 columns of the fused nodes, for a pass's fallback.
    fn materialize(&self, scalars: &[f64], scratch: &mut [f64], len: usize, iotas: Iotas) {
        for &(n, slot) in &self.iotas {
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
        for &(n, op, ..) in &self.fused {
            let mut words = [0i32; CHUNK];
            self.eval(Arg::Col(n), scalars, scratch, len, iotas, &mut words[..len]);
            let unsigned = op == NumberBitwise::ShiftRightUnsigned;
            for (out, &word) in scratch[usize::from(n) * CHUNK..][..len]
                .iter_mut()
                .zip(&words[..len])
            {
                *out = if unsigned {
                    f64::from(word as u32)
                } else {
                    f64::from(word)
                };
            }
        }
    }

    /// The int32 words (ToInt32) of `arg` over the chunk into `out`: a fused node's computed
    /// here from its operands, an exclusive iota's from its induction, a scalar's broadcast, and
    /// any other column's converted.
    fn eval(
        &self,
        arg: Arg,
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
        out: &mut [i32],
    ) {
        match arg {
            Arg::Scalar(slot) => out.fill(int32_word(scalars[usize::from(slot)])),
            Arg::Col(n) => {
                if let Some(&(_, slot)) = self.iotas.iter().find(|&&(m, _)| m == n) {
                    let (first, step) = (
                        iotas.firsts[usize::from(slot)],
                        iotas.steps[usize::from(slot)],
                    );
                    let (mut x, step) = ((first + step * iotas.done as i64) as i32, step as i32);
                    for o in out.iter_mut() {
                        *o = x;
                        x = quench_runtime::staged::int_math::int_add(x, step);
                    }
                } else if let Some(&(_, op, a, b)) = self.fused.iter().find(|&&(m, ..)| m == n) {
                    self.eval_fused(op, (a, b), scalars, scratch, len, iotas, out);
                } else {
                    for (o, &x) in out
                        .iter_mut()
                        .zip(&scratch[usize::from(n) * CHUNK..][..len])
                    {
                        *o = int32_word(x);
                    }
                }
            }
            Arg::Phi(_) | Arg::Affine(_) => unreachable!("a fused node reads columns and scalars"),
        }
    }

    /// A fused bitwise node's words: its left operand's, combined with its right operand's (a
    /// scalar's broadcast word, or the words of a column) by `op` (`eval`).
    fn eval_fused(
        &self,
        op: NumberBitwise,
        (a, b): (Arg, Arg),
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
        out: &mut [i32],
    ) {
        self.eval(a, scalars, scratch, len, iotas, out);
        let mut right = [0i32; CHUNK];
        let constant = match b {
            Arg::Scalar(slot) => Some(int32_word(scalars[usize::from(slot)])),
            _ => {
                self.eval(b, scalars, scratch, len, iotas, &mut right[..len]);
                None
            }
        };
        combine_words(op, out, constant, &right[..len]);
    }
}

/// Combines a fused bitwise node's left words `out` by `op` with its right operand: the broadcast
/// word `constant`, else the words `right` (`Fusion::eval_fused`).
fn combine_words(op: NumberBitwise, out: &mut [i32], constant: Option<i32>, right: &[i32]) {
    macro_rules! combine {
        ($f:expr) => {
            match constant {
                Some(c) => out.iter_mut().for_each(|o| *o = $f(*o, c)),
                None => out
                    .iter_mut()
                    .zip(right.iter())
                    .for_each(|(o, &r)| *o = $f(*o, r)),
            }
        };
    }
    match op {
        NumberBitwise::And => combine!(|l: i32, r: i32| l & r),
        NumberBitwise::Or => combine!(|l: i32, r: i32| l | r),
        NumberBitwise::Xor => combine!(|l: i32, r: i32| l ^ r),
        _ => {
            combine!(|l: i32, r: i32| quench_runtime::vm::operations::int32_bitwise_bits(op, l, r))
        }
    }
}

/// Whether node `n` only the chain reads (one reader, no later reader), and then marks it fused:
/// an iota (`iotas`), or a bitwise column node whose operands are scalars or columns (`fused`,
/// its operands fused first where they can be). `false` where `n` keeps its column.
pub(super) fn fuse(
    shape: &Shape,
    side: &[u16],
    n: u16,
    iotas: &mut Vec<(u16, u8)>,
    fused: &mut Vec<(u16, NumberBitwise, Arg, Arg)>,
) -> bool {
    let node = shape.nodes[usize::from(n)];
    let readers = shape
        .nodes
        .iter()
        .map(|other| usize::from(other.a == Arg::Col(n)) + usize::from(other.b == Arg::Col(n)))
        .sum::<usize>();
    if readers != 1 || read_later(shape, side, n) || node.seq || node.dead {
        return false;
    }
    if iotas.iter().any(|&(m, _)| m == n) || fused.iter().any(|&(m, ..)| m == n) {
        return true;
    }
    match node.op {
        NodeOp::Iota { index } => {
            iotas.push((n, index));
            true
        }
        NodeOp::Number(quench_runtime::staged::BinaryClass::Bitwise(op)) if !node.hoisted => {
            fuse_bitwise(shape, side, n, op, (node.a, node.b), iotas, fused)
        }
        _ => false,
    }
}

/// Fuses the bitwise node `n` with operands `operands`, which must be scalars or columns, after
/// its column operands are fused (`fuse`). `false` where an operand is none of those.
fn fuse_bitwise(
    shape: &Shape,
    side: &[u16],
    n: u16,
    op: NumberBitwise,
    (a, b): (Arg, Arg),
    iotas: &mut Vec<(u16, u8)>,
    fused: &mut Vec<(u16, NumberBitwise, Arg, Arg)>,
) -> bool {
    if !a.is_column_or_scalar() || !b.is_column_or_scalar() {
        return false;
    }
    for arg in [a, b] {
        if let Arg::Col(m) = arg {
            fuse(shape, side, m, iotas, fused);
        }
    }
    fused.push((n, op, a, b));
    true
}
