//! A chain recurrence (`Chain`): its links run per iteration, or on int32 words, masks or
//! integer pairs (`run_wrap`), with the scalar pass's helpers (`Part`, `sequence`).
use super::*;

/// The fewest links an integer chain wrapping to int32 has (`(a * 3 + i) | 0`).
const MIN_WRAP_LINKS: usize = 2;

/// A single recurrence whose cycle is a chain of operators, each reading the previous one's
/// value and one column or scalar.
pub(crate) struct Chain {
    pub links: Vec<Link>,
    /// Scalars the links read, each broadcast to its column after the nodes' and the dump's:
    /// (scalar slot, element offset).
    pub broadcasts: Vec<(u8, u32)>,
    /// Whether every link is an int32 bitwise operator (all but the zero-fill shift): the
    /// recurrence's value is then an int32 after its first link, whatever its operands, and the
    /// chain runs on int32 words (`run_int32`).
    pub int32: bool,
    /// Whether every link is `& | ^` and only the last one's result column is read: the chain
    /// is then one `v = (v & A) ^ B` per iteration, its masks computed column by column
    /// (`run_masks`).
    pub masks: bool,
    /// Whether the chain is integer arithmetic ending in an int32 bitwise link (`(a * 3 + i) | 0`):
    /// it then runs on int32 words where binary64 is exact (`run_wrap`).
    pub wrap: bool,
    /// The column nodes only the chain reads, whose words it computes itself.
    pub fusion: Fusion,
    /// The dump column's element offset.
    pub dump: u32,
}

#[quench_macros::ext(ChainOps1)]
impl Chain {
    fn of(shape: &Shape, cycle: &[u16], side: &[u16]) -> Option<Self> {
        let dump = column_offset(shape.nodes.len())?;
        let (links, broadcasts) = links_of(shape, cycle, side, dump)?;
        let (int32, masks, wrap) = link_flags(&links, dump);
        let fusion = if wrap || masks {
            fusion_of(shape, side, &links, &broadcasts)
        } else {
            Fusion {
                iotas: Vec::new(),
                fused: Vec::new(),
            }
        };
        Some(Self {
            links,
            broadcasts,
            int32,
            masks,
            wrap,
            fusion,
            dump,
        })
    }

    /// Columns past the nodes' this chain uses: the dump and the broadcasts.
    fn columns(&self) -> usize {
        1 + self.broadcasts.len()
    }

    fn run(&self, phis: &mut [f64], scalars: &[f64], scratch: &mut [f64], len: usize) {
        for &(slot, offset) in &self.broadcasts {
            scratch[offset as usize..][..len].fill(scalars[usize::from(slot)]);
        }
        if self.int32 {
            return self.run_int32(phis, scratch, len);
        }
        let base = scratch.as_mut_ptr();
        let mut value = phis[0];
        for k in 0..len {
            // SAFETY: every offset is a column's start inside `scratch` (`Recurrence::columns`)
            // and `k < len <= CHUNK`; no link's operand column is a link's result column.
            unsafe {
                let row = base.add(k);
                for link in &self.links {
                    value = link.code.apply(value, *row.add(link.operand as usize));
                    *row.add(link.out as usize) = value;
                }
            }
        }
        phis[0] = value;
    }

    /// `run` for an integer chain on int32 words: `false` (nothing done) where an operand is no
    /// int32 or binary64 might round. Each arithmetic link maps the value as `v -> v * a + b`
    /// (`+ x`: (1, x); `- x`: (1, -x); `x -`: (-1, x); `* x`: (x, 0)); maps of that form compose,
    /// so the links fold into one pair per iteration. Where every intermediate value stays below
    /// 2^53 the binary64 results are the exact integers, and the last link's ToInt32 of an exact
    /// integer is that integer modulo 2^32: the same as wrapping int32 arithmetic. A pair's
    /// parts stay constants, or for `b` a linear function of the iteration (an induction), until
    /// a column operand makes them columns; the recurrence then runs one multiply and add per
    /// iteration, with the induction in a register (`(a * 3 + i) | 0`: imul, add, add).
    fn run_wrap(
        &self,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
    ) -> bool {
        const WORD: f64 = 4294967296.0;
        if len == 0 {
            return true;
        }
        let entry = phis[0];
        if !(entry.abs() <= WORD && entry.trunc() == entry) {
            return false;
        }
        let Some((last, links)) = self.links.split_last() else {
            return false;
        };
        let mut x = [0i32; CHUNK];
        let x = &mut x[..len];
        let (mut a_column, mut b_column) = ([0i32; CHUNK], [0i32; CHUNK]);
        let (a_column, b_column) = (&mut a_column[..len], &mut b_column[..len]);
        let Some((a, b)) =
            self.wrap_pairs(links, scalars, scratch, len, iotas, x, a_column, b_column)
        else {
            return false;
        };
        let Some(value) = self.wrap_last(
            last,
            (a, b),
            (&*a_column, &*b_column),
            x,
            scalars,
            scratch,
            len,
            iotas,
            entry,
        ) else {
            return false;
        };
        phis[0] = value;
        true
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
        let Code::Bits { op, reversed } = last.code else {
            return None;
        };
        let Some((operand, _)) = self.operand(last, scalars, scratch, len, iotas, x) else {
            return None;
        };
        let masks = last_masks(op, operand);
        if masks.is_none() {
            operand.fill(x);
        }
        let unsigned = op == NumberBitwise::ShiftRightUnsigned;
        let write = last.out != self.dump;
        let out = &mut scratch[last.out as usize..][..len];
        let value = last_sequence(
            LastLink {
                op,
                reversed,
                masks,
                write,
                unsigned,
            },
            (a, b),
            (a_column, b_column),
            x,
            entry as i64 as i32,
            len,
            out,
        );
        Some(if unsigned {
            f64::from(value as u32)
        } else {
            f64::from(value)
        })
    }

    /// A link's operand as a pair part (a broadcast constant, an induction, or a column of
    /// int32 words written into `x`) and its largest magnitude in the chunk; `None` where an
    /// element is no int32.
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
            let c = super::super::run::exact_int32(scalars[usize::from(slot)])?;
            return Some((Part::Const(c), f64::from(c).abs()));
        }
        let n = link.operand as usize / CHUNK;
        if let Some(&(_, slot)) = self
            .fusion
            .iotas
            .iter()
            .find(|&&(m, _)| usize::from(m) == n)
        {
            let (first, step) = (
                iotas.firsts[usize::from(slot)],
                iotas.steps[usize::from(slot)],
            );
            let start = first + step * iotas.done as i64;
            let end = start + step * (len as i64 - 1);
            let magnitude = start.unsigned_abs().max(end.unsigned_abs()) as f64;
            return Some((
                Part::Linear {
                    start: start as i32,
                    step: step as i32,
                },
                magnitude,
            ));
        }
        if let Some(&(_, op, ..)) = self
            .fusion
            .fused
            .iter()
            .find(|&&(m, ..)| usize::from(m) == n)
        {
            self.fusion
                .eval(Arg::Col(n as u16), scalars, scratch, len, iotas, x);
            let magnitude = if op == NumberBitwise::ShiftRightUnsigned {
                WORD_MAGNITUDE
            } else {
                INT32_MAGNITUDE
            };
            return Some((Part::Column, magnitude));
        }
        let column = &scratch[link.operand as usize..][..len];
        let mut exact = true;
        // Only an int32 column is bounded by 2^31 (`exact_int32` wraps any safe integer).
        for (o, &value) in x.iter_mut().zip(column) {
            let word = super::super::run::exact_int32(value).unwrap_or(0);
            exact &= f64::from(word) == value;
            *o = word;
        }
        exact.then_some((Part::Column, INT32_MAGNITUDE))
    }

    /// One link of a mask chain folded into the chunk's masks: each iteration's `v -> (v & and) ^ xor`
    /// composed with the link's, the link's operand as `words` unless it is a broadcast (`run_masks`).
    fn mask_link(
        &self,
        link: &Link,
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
        and: &mut [i32],
        xor: &mut [i32],
        words: &mut [i32],
    ) {
        let Code::Bits { op, .. } = link.code else {
            unreachable!("a mask chain's links are bitwise")
        };
        let broadcast = self
            .broadcasts
            .iter()
            .find(|&&(_, offset)| offset == link.operand)
            .map(|&(slot, _)| int32_word(scalars[usize::from(slot)]));
        if broadcast.is_none() {
            self.fusion.eval(
                Arg::Col((link.operand as usize / CHUNK) as u16),
                scalars,
                scratch,
                len,
                iotas,
                words,
            );
        }
        macro_rules! fold {
            (|$x:ident, $a:ident, $b:ident| $body:expr) => {
                match broadcast {
                    Some($x) => and
                        .iter_mut()
                        .zip(xor.iter_mut())
                        .for_each(|($a, $b)| $body),
                    None => and
                        .iter_mut()
                        .zip(xor.iter_mut())
                        .zip(words.iter())
                        .for_each(|(($a, $b), &$x)| $body),
                }
            };
        }
        match op {
            NumberBitwise::And => fold!(|x, a, b| {
                *a &= x;
                *b &= x;
            }),
            NumberBitwise::Or => fold!(|x, a, b| {
                *a &= !x;
                *b |= x;
            }),
            NumberBitwise::Xor => fold!(|x, _a, b| {
                *b ^= x;
            }),
            _ => unreachable!("a mask chain's links are & | ^"),
        }
    }

    /// A chain of `& | ^` links as masks: each link maps the value as `v -> (v & a) ^ b` (`& x`:
    /// a = x, b = 0; `| x`: a = !x, b = x; `^ x`: a = !0, b = x), and maps of that form compose
    /// (`(v & a1 ^ b1) & a2 ^ b2 = v & (a1 & a2) ^ (b1 & a2 ^ b2)`), so the links fold column by
    /// column into one pair per iteration and the recurrence runs one and, one xor per iteration.
    fn run_masks(
        &self,
        phis: &mut [f64],
        scalars: &[f64],
        scratch: &mut [f64],
        len: usize,
        iotas: Iotas,
    ) {
        if len == 0 {
            return;
        }
        let mut and = [-1i32; CHUNK];
        let mut xor = [0i32; CHUNK];
        let mut words = [0i32; CHUNK];
        let (and, xor, words) = (&mut and[..len], &mut xor[..len], &mut words[..len]);
        for link in &self.links {
            self.mask_link(link, scalars, scratch, len, iotas, and, xor, words);
        }
        let mut value = int32_word(phis[0]);
        let last = self.links.last().map_or(self.dump, |link| link.out);
        if last == self.dump {
            for (&a, &b) in and.iter().zip(xor.iter()) {
                value = (value & a) ^ b;
            }
        } else {
            for ((&a, &b), out) in and
                .iter()
                .zip(xor.iter())
                .zip(&mut scratch[last as usize..][..len])
            {
                value = (value & a) ^ b;
                *out = f64::from(value);
            }
        }
        phis[0] = f64::from(value);
    }

    /// The chain of int32 bitwise links on int32 words: each link's ToInt32 of its operand is
    /// the operand itself for an int32 Number (one conversion and compare), the recurrence's value
    /// stays a word between links, and only result columns a later reader needs see a Number.
    fn run_int32(&self, phis: &mut [f64], scratch: &mut [f64], len: usize) {
        if len == 0 {
            return;
        }
        let base = scratch.as_mut_ptr();
        let mut value = int32_word(phis[0]);
        for k in 0..len {
            // SAFETY: as `run`'s.
            unsafe {
                let row = base.add(k);
                for link in &self.links {
                    let Code::Bits { op, reversed } = link.code else {
                        unreachable!("an int32 chain's links are bitwise")
                    };
                    let x = int32_word(*row.add(link.operand as usize));
                    let (left, right) = if reversed { (x, value) } else { (value, x) };
                    value = quench_runtime::vm::operations::int32_bitwise_bits(op, left, right);
                    *row.add(link.out as usize) = f64::from(value);
                }
            }
        }
        phis[0] = f64::from(value);
    }
}

/// A part of an integer chain's per-iteration pair `v -> v * a + b` (`Chain::run_wrap`): the same
/// word every iteration, an induction's `start + step * k`, or a column of words.
#[derive(Clone, Copy)]
enum Part {
    Const(i32),
    Linear { start: i32, step: i32 },
    Column,
}

impl Part {
    #[inline(always)]
    fn at(self, k: usize, column: &[i32]) -> i32 {
        match self {
            Self::Const(c) => c,
            Self::Linear { start, step } => start.wrapping_add(step.wrapping_mul(k as i32)),
            Self::Column => column[k],
        }
    }

    /// Writes the part's words into `column` (a column part's words are there already).
    fn fill(self, column: &mut [i32]) {
        match self {
            Self::Const(c) => column.fill(c),
            Self::Linear { .. } => {
                for (k, o) in column.iter_mut().enumerate() {
                    *o = self.at(k, &[]);
                }
            }
            Self::Column => {}
        }
    }

    fn neg(self, column: &mut [i32]) -> Self {
        match self {
            Self::Const(c) => Self::Const(c.wrapping_neg()),
            Self::Linear { start, step } => Self::Linear {
                start: start.wrapping_neg(),
                step: step.wrapping_neg(),
            },
            Self::Column => {
                column.iter_mut().for_each(|o| *o = o.wrapping_neg());
                Self::Column
            }
        }
    }

    fn scale(self, c: i32, column: &mut [i32]) -> Self {
        match self {
            Self::Const(v) => Self::Const(v.wrapping_mul(c)),
            Self::Linear { start, step } => Self::Linear {
                start: start.wrapping_mul(c),
                step: step.wrapping_mul(c),
            },
            Self::Column => {
                column.iter_mut().for_each(|o| *o = o.wrapping_mul(c));
                Self::Column
            }
        }
    }

    /// `self + other`, with a column part's words in `column` (self's) and `x` (other's).
    fn add(self, other: Self, column: &mut [i32], x: &[i32]) -> Self {
        match (self, other) {
            (Self::Const(a), Self::Const(b)) => Self::Const(a.wrapping_add(b)),
            (Self::Const(c), Self::Linear { start, step })
            | (Self::Linear { start, step }, Self::Const(c)) => Self::Linear {
                start: start.wrapping_add(c),
                step,
            },
            (
                Self::Linear {
                    start: s1,
                    step: t1,
                },
                Self::Linear {
                    start: s2,
                    step: t2,
                },
            ) => Self::Linear {
                start: s1.wrapping_add(s2),
                step: t1.wrapping_add(t2),
            },
            _ => {
                self.fill(column);
                for (k, o) in column.iter_mut().enumerate() {
                    *o = o.wrapping_add(other.at(k, x));
                }
                Self::Column
            }
        }
    }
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
            out[k] = if unsigned {
                f64::from(value as u32)
            } else {
                f64::from(value)
            };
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
        (NumberBitwise::Xor, Part::Const(c)) => Some((-1, c)),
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
    let LastLink {
        op,
        reversed,
        masks,
        write,
        unsigned,
    } = link;
    macro_rules! last {
        ($a:expr, $b:expr) => {
            match (masks, write) {
                (Some((-1, 0)), false) => {
                    sequence::<false>(entry, len, $a, $b, |v, _| v, out, unsigned)
                }
                (Some((m, p)), false) => {
                    sequence::<false>(entry, len, $a, $b, |v, _| (v & m) ^ p, out, unsigned)
                }
                (Some((m, p)), true) => {
                    sequence::<true>(entry, len, $a, $b, |v, _| (v & m) ^ p, out, unsigned)
                }
                (None, _) => sequence::<true>(
                    entry,
                    len,
                    $a,
                    $b,
                    |v, k| {
                        let (left, right) = if reversed { (x[k], v) } else { (v, x[k]) };
                        quench_runtime::vm::operations::int32_bitwise_bits(op, left, right)
                    },
                    out,
                    unsigned,
                ),
            }
        };
    }
    macro_rules! b {
        ($a:expr) => {
            match b {
                Part::Const(c) => last!($a, |_| c),
                Part::Linear { start, step } => last!($a, |k: usize| start
                    .wrapping_add(step.wrapping_mul(k as i32))),
                Part::Column => last!($a, |k: usize| b_column[k]),
            }
        };
    }
    match a {
        Part::Const(1) => b!(|_| 1),
        Part::Const(c) => b!(|_| c),
        _ => b!(|k: usize| a_column[k]),
    }
}

/// The element offset of node `n`'s column in the scratch, where a `u32` holds it.
fn column_offset(n: usize) -> Option<u32> {
    u32::try_from(n * CHUNK).ok()
}

/// The links of a chain's cycle in order, and the scalars they broadcast into columns after the
/// nodes' and the dump's (`Chain::of`). A link's result column is the dump unless a reader needs it.
fn links_of(
    shape: &Shape,
    cycle: &[u16],
    side: &[u16],
    dump: u32,
) -> Option<(Vec<Link>, Vec<(u8, u32)>)> {
    let mut broadcasts = Vec::new();
    let mut links = Vec::with_capacity(cycle.len());
    for &id in cycle {
        let node = shape.nodes[usize::from(id)];
        let left = recurrent(shape, node.a);
        let operand = match if left { node.b } else { node.a } {
            Arg::Col(n) => column_offset(usize::from(n))?,
            Arg::Scalar(slot) => {
                let offset = column_offset(shape.nodes.len() + 1 + broadcasts.len())?;
                broadcasts.push((slot, offset));
                offset
            }
            _ => return None,
        };
        let out = if read_later(shape, side, id) {
            column_offset(usize::from(id))?
        } else {
            dump
        };
        links.push(Link {
            code: Code::of(node.op, left),
            operand,
            out,
        });
    }
    Some((links, broadcasts))
}

/// Whether a chain's links are all int32 bitwise operators, whether it is a mask chain (`& | ^`
/// with only its last result read) and whether it is an integer chain ending in a bitwise link
/// (`Chain::int32`, `masks`, `wrap`).
fn link_flags(links: &[Link], dump: u32) -> (bool, bool, bool) {
    let int32 = links.iter().all(|link| matches!(link.code, Code::Bits { op, .. } if op != NumberBitwise::ShiftRightUnsigned));
    let logic = |link: &Link| {
        matches!(
            link.code,
            Code::Bits {
                op: NumberBitwise::And | NumberBitwise::Or | NumberBitwise::Xor,
                ..
            }
        )
    };
    let masks = links.iter().all(logic)
        && links[..links.len().saturating_sub(1)]
            .iter()
            .all(|link| link.out == dump);
    let integer = |link: &Link| {
        matches!(
            link.code,
            Code::Add | Code::Multiply | Code::Subtract | Code::SubtractFrom
        )
    };
    let wrap = !int32
        && !masks
        && links.len() >= MIN_WRAP_LINKS
        && links
            .last()
            .is_some_and(|link| matches!(link.code, Code::Bits { .. }))
        && links[..links.len() - 1]
            .iter()
            .all(|link| integer(link) && link.out == dump);
    (int32, masks, wrap)
}

/// The fused columns a wrap or mask chain's links read, collected by `fuse` (`Chain::of`).
fn fusion_of(shape: &Shape, side: &[u16], links: &[Link], broadcasts: &[(u8, u32)]) -> Fusion {
    let mut iotas = Vec::new();
    let mut fused = Vec::new();
    for link in links {
        let n = link.operand as usize / CHUNK;
        if n < shape.nodes.len() && !is_broadcast(broadcasts, link.operand) {
            fuse(shape, side, n as u16, &mut iotas, &mut fused);
        }
    }
    Fusion { iotas, fused }
}

fn is_broadcast(broadcasts: &[(u8, u32)], offset: u32) -> bool {
    broadcasts.iter().any(|&(_, o)| o == offset)
}
