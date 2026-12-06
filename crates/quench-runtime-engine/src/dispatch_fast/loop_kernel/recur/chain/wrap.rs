//! The integer wrap chain (`run_wrap`): the composed pair `v -> v * a + b` of its links before the
//! last, and the last bitwise link applied to it, over int32 words.
use super::super::super::run::exact_int32;
use super::part::Part;
use super::*;

impl Chain {
    /// The chunk's value of an integer chain from `entry` (`run_wrap`): the composed pair of the
    /// links before the last, then the last link applied to it.
    pub(super) fn wrap_value(
        &self,
        entry: f64,
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
    ) -> Option<f64> {
        let (last, links) = self.links.split_last()?;
        let mut x = [0i32; CHUNK];
        let x = &mut x[..len];
        let (mut a_column, mut b_column) = ([0i32; CHUNK], [0i32; CHUNK]);
        let (a_column, b_column) = (&mut a_column[..len], &mut b_column[..len]);
        let (a, b) = self.wrap_pairs(links, scalars, scratch, len, iotas, x, a_column, b_column)?;
        self.wrap_last(
            last,
            (a, b),
            (&*a_column, &*b_column),
            x,
            scalars,
            scratch,
            len,
            iotas,
            entry,
        )
    }

    /// The composed pair `v -> v * a + b` of the chain's links before its last one (`run_wrap`),
    /// with the columns of any part that becomes a column in `a_column` and `b_column`. `None`
    /// where a link is no integer operation or its operand is no int32, or the bound might pass
    /// the exact integers.
    fn wrap_pairs(
        &self,
        links: &[Link],
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
        x: &mut [i32],
        a_column: &mut [i32],
        b_column: &mut [i32],
    ) -> Option<(Part, Part)> {
        const EXACT: f64 = 9007199254740992.0;
        let mut bound = WORD_MAGNITUDE;
        let mut pair = (Part::Const(1), Part::Const(0));
        for link in links {
            let Some((operand, magnitude)) = self.operand(link, scalars, scratch, len, iotas, x)
            else {
                return None;
            };
            pair = compose_link(link, operand, pair, (&mut *a_column, &mut *b_column), x)?;
            bound = if matches!(link.code, Code::Multiply) {
                bound * magnitude
            } else {
                bound + magnitude
            };
            if bound >= EXACT {
                return None;
            }
        }
        Some(pair)
    }

    /// `run_wrap`'s last link, a bitwise one applied to the pair `(a, b)` (`a_column`, `b_column`
    /// its columns) from `entry`: the chunk's values written to the link's column where a later
    /// reader needs them, and the recurrence's value after the chunk. `None` where the link is no
    /// bitwise operation or its operand is no int32.
    fn wrap_last(
        &self,
        last: &Link,
        (a, b): (Part, Part),
        (a_column, b_column): (&[i32], &[i32]),
        x: &mut [i32],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
        entry: f64,
    ) -> Option<f64> {
        let link = self.last_link_of(last, scalars, scratch, len, iotas, x)?;
        let out = &mut scratch[last.out as usize..][..len];
        let value = last_sequence(
            link,
            (a, b),
            (a_column, b_column),
            x,
            entry as i64 as i32,
            len,
            out,
        );
        Some(word_number(value, link.unsigned))
    }

    /// The bitwise last link of `wrap_last` with its operand's masks: where the operand is no
    /// constant its words are left in `x`. `None` where the link is no bitwise operation.
    fn last_link_of(
        &self,
        last: &Link,
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
        x: &mut [i32],
    ) -> Option<LastLink> {
        let Code::Bits { op, reversed } = last.code else {
            return None;
        };
        let (operand, _) = self.operand(last, scalars, scratch, len, iotas, x)?;
        let masks = last_masks(op, operand);
        if masks.is_none() {
            operand.fill(x);
        }
        Some(LastLink {
            op,
            reversed,
            masks,
            write: last.out != self.dump,
            unsigned: op == NumberBitwise::ShiftRightUnsigned,
        })
    }

    /// A link's operand as a pair part (a broadcast constant, an induction, or a column of int32
    /// words written into `x`) and its largest magnitude in the chunk; `None` where an element is no int32.
    fn operand(
        &self,
        link: &Link,
        scalars: &[f64],
        scratch: &[f64],
        len: usize,
        iotas: Iotas,
        x: &mut [i32],
    ) -> Option<(Part, f64)> {
        if let Some(&(slot, _)) = self
            .broadcasts
            .iter()
            .find(|&&(_, offset)| offset == link.operand)
        {
            let c = exact_int32(scalars[usize::from(slot)])?;
            return Some((Part::Const(c), f64::from(c).abs()));
        }
        let n = link.operand as usize / CHUNK;
        if let Some(&(_, slot)) = self
            .fusion
            .iotas
            .iter()
            .find(|&&(m, _)| usize::from(m) == n)
        {
            return Some(induction_operand(iotas, slot, len));
        }
        if let Some(&(_, op, ..)) = self
            .fusion
            .fused
            .iter()
            .find(|&&(m, ..)| usize::from(m) == n)
        {
            self.fusion
                .eval(Arg::Col(n as u16), scalars, scratch, len, iotas, x);
            return Some((Part::Column, fused_magnitude(op)));
        }
        int32_column(&scratch[link.operand as usize..][..len], x)
    }
}

/// The largest magnitude of a fused column's words: a zero-fill shift's are unsigned.
fn fused_magnitude(op: NumberBitwise) -> f64 {
    if op == NumberBitwise::ShiftRightUnsigned {
        WORD_MAGNITUDE
    } else {
        INT32_MAGNITUDE
    }
}

/// The induction of slot `slot` over a chunk of `len` iterations from `iotas`'s done count, as a
/// linear part, with its largest magnitude (`Chain::operand`).
fn induction_operand(iotas: Iotas, slot: u8, len: usize) -> (Part, f64) {
    let (first, step) = (
        iotas.firsts[usize::from(slot)],
        iotas.steps[usize::from(slot)],
    );
    let start = first + step * iotas.done as i64;
    let end = start + step * (len as i64 - 1);
    let magnitude = start.unsigned_abs().max(end.unsigned_abs()) as f64;
    (
        Part::Linear {
            start: start as i32,
            step: step as i32,
        },
        magnitude,
    )
}

/// A scratch column's elements as int32 words written into `x`, as a column part, where every
/// element is an int32 (`Chain::operand`); `None` otherwise.
fn int32_column(column: &[f64], x: &mut [i32]) -> Option<(Part, f64)> {
    let mut exact = true;
    // Only an int32 column is bounded by 2^31 (`exact_int32` wraps any safe integer).
    for (o, &value) in x.iter_mut().zip(column) {
        let word = exact_int32(value).unwrap_or(0);
        exact &= f64::from(word) == value;
        *o = word;
    }
    exact.then_some((Part::Column, INT32_MAGNITUDE))
}

/// The recurrence `v = last(v * a(k) + b(k), k)` over `len` iterations from `value`, writing
/// each value to `out` where `WRITE`.
#[inline(always)]
fn sequence<const WRITE: bool>(
    mut value: i32,
    len: usize,
    a: impl Fn(usize) -> i32,
    b: impl Fn(usize) -> i32,
    last: impl Fn(i32, usize) -> i32,
    out: &mut [f64],
    unsigned: bool,
) -> i32 {
    for k in 0..len {
        value = last(value.wrapping_mul(a(k)).wrapping_add(b(k)), k);
        if WRITE {
            out[k] = word_number(value, unsigned);
        }
    }
    value
}

/// A composed link's pair `(a, b)` after one more integer link (`wrap_pairs`): `x` is the link's
/// operand as words, and a column part is written into its column (`a_column`, `b_column`).
fn compose_link(
    link: &Link,
    operand: Part,
    (a, b): (Part, Part),
    (a_column, b_column): (&mut [i32], &mut [i32]),
    x: &mut [i32],
) -> Option<(Part, Part)> {
    let negate = matches!(link.code, Code::Subtract);
    Some(match link.code {
        Code::Add | Code::Subtract => {
            let operand = if negate { operand.neg(x) } else { operand };
            (a, b.add(operand, b_column, x))
        }
        Code::SubtractFrom => (a.neg(a_column), b.neg(b_column).add(operand, b_column, x)),
        Code::Multiply => match operand {
            Part::Const(c) => (a.scale(c, a_column), b.scale(c, b_column)),
            _ => scale_by_column(operand, (a, b), (a_column, b_column), x),
        },
        _ => return None,
    })
}

/// The pair `(a, b)` times a column operand's words `x`: both parts become columns (`compose_link`).
fn scale_by_column(
    operand: Part,
    (a, b): (Part, Part),
    (a_column, b_column): (&mut [i32], &mut [i32]),
    x: &mut [i32],
) -> (Part, Part) {
    operand.fill(x);
    a.fill(a_column);
    b.fill(b_column);
    a_column
        .iter_mut()
        .zip(b_column.iter_mut())
        .zip(x.iter())
        .for_each(|((a, b), &x)| {
            *a = a.wrapping_mul(x);
            *b = b.wrapping_mul(x);
        });
    (Part::Column, Part::Column)
}

/// The last link's constant operand as the masks `(v & m) ^ p` of its `& | ^` (`wrap_last`), `None`
/// where the operand is no constant.
fn last_masks(op: NumberBitwise, operand: Part) -> Option<(i32, i32)> {
    match (op, operand) {
        (NumberBitwise::And, Part::Const(c)) => Some((c, 0)),
        (NumberBitwise::Or, Part::Const(c)) => Some((!c, c)),
        (NumberBitwise::Xor, Part::Const(c)) => Some((ALL_BITS, c)),
        _ => None,
    }
}

/// The bitwise last link of an integer chain (`wrap_last`): its operator, operand order, masks,
/// whether its values are written, and whether it is a zero-fill shift.
#[derive(Clone, Copy)]
struct LastLink {
    op: NumberBitwise,
    reversed: bool,
    masks: Option<(i32, i32)>,
    write: bool,
    unsigned: bool,
}

/// The last link applied over `len` iterations of the pair `(a, b)` from `entry` (`wrap_last`):
/// the value after the chunk, its values written to `out` where the link is written.
fn last_sequence(
    link: LastLink,
    (a, b): (Part, Part),
    (a_column, b_column): (&[i32], &[i32]),
    x: &[i32],
    entry: i32,
    len: usize,
    out: &mut [f64],
) -> i32 {
    match a {
        Part::Const(1) => last_over_b(link, |_| 1, (b, b_column), x, entry, len, out),
        Part::Const(c) => last_over_b(link, |_| c, (b, b_column), x, entry, len, out),
        _ => last_over_b(
            link,
            |k: usize| a_column[k],
            (b, b_column),
            x,
            entry,
            len,
            out,
        ),
    }
}

/// `last_sequence` over the operand part `b` of the pair (a constant, an induction or a column).
fn last_over_b(
    link: LastLink,
    a: impl Fn(usize) -> i32,
    (b, b_column): (Part, &[i32]),
    x: &[i32],
    entry: i32,
    len: usize,
    out: &mut [f64],
) -> i32 {
    match b {
        Part::Const(c) => last_link(link, a, |_| c, x, entry, len, out),
        Part::Linear { start, step } => last_link(
            link,
            a,
            |k: usize| start.wrapping_add(step.wrapping_mul(k as i32)),
            x,
            entry,
            len,
            out,
        ),
        Part::Column => last_link(link, a, |k: usize| b_column[k], x, entry, len, out),
    }
}

/// The mask of every bit: `v & ALL_BITS` is `v`.
const ALL_BITS: i32 = -1;

/// The last link over pair operands `a` and `b`: its masks where it has them, else its word
/// operator on `x`.
fn last_link(
    link: LastLink,
    a: impl Fn(usize) -> i32,
    b: impl Fn(usize) -> i32,
    x: &[i32],
    entry: i32,
    len: usize,
    out: &mut [f64],
) -> i32 {
    let unsigned = link.unsigned;
    match (link.masks, link.write) {
        (Some((ALL_BITS, 0)), false) => {
            sequence::<false>(entry, len, a, b, |v, _| v, out, unsigned)
        }
        (Some((m, p)), false) => {
            sequence::<false>(entry, len, a, b, |v, _| (v & m) ^ p, out, unsigned)
        }
        (Some((m, p)), true) => {
            sequence::<true>(entry, len, a, b, |v, _| (v & m) ^ p, out, unsigned)
        }
        (None, _) => sequence::<true>(
            entry,
            len,
            a,
            b,
            |v, k| {
                let (left, right) = if link.reversed { (x[k], v) } else { (v, x[k]) };
                quench_runtime::vm::operations::int32_bitwise_bits(link.op, left, right)
            },
            out,
            unsigned,
        ),
    }
}

/// A chunk word as its Number: unsigned for a zero-fill shift.
#[inline(always)]
fn word_number(value: i32, unsigned: bool) -> f64 {
    if unsigned {
        f64::from(value as u32)
    } else {
        f64::from(value)
    }
}
