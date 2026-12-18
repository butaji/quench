//! Fixed-point representation inference over a region's webs from VM specialization feedback.

use super::*;
use crate::compiled::lane_interface::OperandKinds;
use quench_runtime::typed_ir::{Rep, Type};
use std::convert::Infallible;

use super::fixpoint::{RepFacts, raise};
use super::{at_least, concat_site, declines, plain, result_repr};

/// Whether row `k` is widened: its index is among `widened` (the rows whose int32 speculation failed),
/// recorded as declining its int32 step (`kinds`, its site's), or a loaded value among widened ones.
fn row_widened(
    widened: &[usize],
    k: usize,
    with_loads: bool,
    kinds: Option<&OperandKinds>,
) -> bool {
    with_loads || widened.contains(&k) || declines(kinds)
}

/// Whether a loaded value (a heap row) is widened: its index is among `widened` rows, or its site's feedback declines.
fn loads_widened(
    decoded: &[Decoded],
    widened: &[usize],
    kinds: &[Option<OperandKinds>],
) -> bool {
    decoded.iter().enumerate().any(|(k, row)| {
        row.heap.is_some()
            && (widened.contains(&k) || declines(kinds.get(k).and_then(Option::as_ref)))
    })
}

/// Where a web starts: unseen where the region is not entered with it, else the narrowest representation
/// that holds the type the compile observed of its register (`seen`), tagged where none does.
fn entry_repr(entered: bool, register: Register, seen: &[Type]) -> Option<Rep> {
    if !entered {
        return None;
    }
    let observed = seen.get(register.index()).copied().unwrap_or(Type::ANY);
    Some(if Rep::Int32.accepts(observed) {
        Rep::Int32
    } else if Rep::Float64.accepts(observed) {
        Rep::Float64
    } else {
        Rep::Tagged
    })
}

/// The u-jit's facts of a region's rows: each writer's result from the row's decoded operation, its operands'
/// representations so far, and the feedback its site observed (`settle_row`).
pub(super) struct Feedback<'a> {
    span: &'a Span<'a>,
    decoded: &'a [Decoded],
    widened: &'a [usize],
    kinds: &'a [Option<OperandKinds>],
    /// Whether one loaded value that left for its int32 speculation widens every loaded value at once.
    loads_widened: bool,
    webs: &'a Webs,
    entry: Vec<Option<Rep>>,
    /// Original (visible, counter) register pairs written by `CountedStep`, whose leading `Move` keeps `plain(widened)`.
    counted_moves: Vec<(Register, Register)>,
}

impl<'a> Feedback<'a> {
    /// The facts of `decoded`'s rows, entered with the types the compile observed (`seen`; dead at the header: none yet).
    pub(super) fn new(
        span: &'a Span<'a>,
        decoded: &'a [Decoded],
        (widened, kinds): (&'a [usize], &'a [Option<OperandKinds>]),
        seen: &[Type],
        webs: &'a Webs,
    ) -> Self {
        let entered = webs.entry_live(span);
        let entry = webs
            .orig
            .iter()
            .enumerate()
            .map(|(web, register)| entry_repr(entered.contains(&web), *register, seen))
            .collect();
        let counted_moves = decoded
            .iter()
            .filter(|row| row.kind == Kind::CountedStep)
            .filter_map(|row| match (row.dst, row.a) {
                (Some(dst), Some(Source::Register(counter))) => {
                    Some((webs.orig[dst.index()], webs.orig[counter.index()]))
                }
                _ => None,
            })
            .collect();
        Self {
            span,
            decoded,
            widened,
            kinds,
            loads_widened: loads_widened(decoded, widened, kinds),
            webs,
            entry,
            counted_moves,
        }
    }

    /// One row's share of a round: its `also` and its destination take the representation their values need.
    fn settle_row(&self, k: usize, reprs: &mut [Option<Rep>]) -> Result<bool, Infallible> {
        let row = &self.decoded[k];
        let site = self.kinds.get(k).and_then(Option::as_ref);
        let also_moved = settle_also(row, reprs) | settle_stored(row, site, reprs);
        let Some(dst) = row.dst else {
            return Ok(also_moved);
        };
        let numbers = self
            .span
            .number_registers()
            .contains(&self.webs.orig[dst.index()])
            || row.global.is_some_and(Access::numeric);
        let result = if concat_site(row, site) {
            Some(Rep::Tagged)
        } else {
            let widened =
                row_widened(self.widened, k, self.loads_widened && row.heap.is_some(), site);
            self.counted_move_repr(row, dst, widened)
                .unwrap_or_else(|| result_repr(row, reprs, widened, numbers))
        };
        let mut dst_moved = raise(&mut reprs[dst.index()], result)?;
        if exact_dst_tagged(row, reprs[dst.index()]) {
            reprs[dst.index()] = Some(Rep::Tagged);
            dst_moved = true;
        }
        Ok(also_moved || dst_moved)
    }

    fn counted_move_repr(
        &self,
        row: &Decoded,
        dst: Register,
        widened: bool,
    ) -> Option<Option<Rep>> {
        let (Kind::Move, None, None, Some(Source::Register(src))) =
            (row.kind, row.heap, row.step, row.a)
        else {
            return None;
        };
        let pair = (self.webs.orig[dst.index()], self.webs.orig[src.index()]);
        self.counted_moves.contains(&pair).then(|| plain(widened))
    }
}

impl RepFacts for Feedback<'_> {
    type Value = Rep;
    type Refusal = Infallible;

    fn webs(&self) -> usize {
        self.webs.orig.len()
    }

    fn rows(&self) -> usize {
        self.decoded.len()
    }

    fn entry(&self, web: usize) -> Result<Option<Rep>, Infallible> {
        Ok(self.entry[web])
    }

    fn settle(&self, row: usize, reprs: &mut [Option<Rep>]) -> Result<bool, Infallible> {
        self.settle_row(row, reprs)
    }
}

/// Raises each register a row writes beside its result (`also`) and any `CountedPrep` window inputs to tagged
/// words, returning whether any representation rose.
fn settle_also(row: &Decoded, reprs: &mut [Option<Rep>]) -> bool {
    let inputs = (row.kind == Kind::CountedPrep).then_some([
        row.a.and_then(register_of),
        row.b.and_then(register_of),
        row.base,
    ]);
    let mut raised = false;
    for reg in row
        .also
        .into_iter()
        .chain(inputs.into_iter().flatten())
        .flatten()
    {
        if !at_least(reprs[reg.index()], Rep::Tagged) {
            reprs[reg.index()] = Some(Rep::Tagged);
            raised = true;
        }
    }
    raised
}

/// Raises a field store's value to a tagged word where the store's site declines (`declines`): the store writes that
/// word into the object's slot, so a producer that speculates an unboxed form only to box it at the store keeps the
/// tagged one. Whether it was raised is the change.
fn settle_stored(row: &Decoded, site: Option<&OperandKinds>, reprs: &mut [Option<Rep>]) -> bool {
    let Some(Source::Register(value)) = row
        .a
        .filter(|_| matches!(row.heap, Some(Heap::SiteStore | Heap::ThisStore)))
    else {
        return false;
    };
    if !declines(site) || at_least(reprs[value.index()], Rep::Tagged) {
        return false;
    }
    reprs[value.index()] = Some(Rep::Tagged);
    true
}

fn is_exact_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ExactAdd
            | Kind::ExactSub
            | Kind::ExactMul
            | Kind::ExactDiv
            | Kind::FloorRem
            | Kind::ExactNeg
            | Kind::ExactAnd
            | Kind::ExactOr
            | Kind::ExactXor
            | Kind::ExactShl
            | Kind::ExactShr
            | Kind::ExactSqrt
            | Kind::ExactFloor
            | Kind::ExactCeil
            | Kind::ExactAbs
            | Kind::ExactMin
            | Kind::ExactMax
    )
}

fn exact_dst_tagged(row: &Decoded, dst_rep: Option<Rep>) -> bool {
    row.heap.is_none()
        && row.step.is_none()
        && is_exact_kind(row.kind)
        && dst_rep == Some(Rep::Float64)
}
