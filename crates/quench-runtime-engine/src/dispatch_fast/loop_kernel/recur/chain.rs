//! A chain recurrence (`Chain`): its links run per iteration, or on int32 words, masks or
//! integer pairs (`run_wrap`), with the scalar pass's helpers (`Part`, `sequence`).
use super::*;

#[path = "chain/masks.rs"]
mod masks;
#[path = "chain/part.rs"]
mod part;
#[path = "chain/wrap.rs"]
mod wrap;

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
        if len == 0 {
            return true;
        }
        let entry = phis[0];
        if !(entry.abs() <= WORD_MAGNITUDE && entry.trunc() == entry) {
            return false;
        }
        let Some(value) = self.wrap_value(entry, scalars, scratch, len, iotas) else {
            return false;
        };
        phis[0] = value;
        true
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
