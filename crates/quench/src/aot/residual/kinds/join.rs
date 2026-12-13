//! Joins of kinds: the int32 widening, the Number and optional joins, and closure sets (`Val::merged`).
use super::*;

/// The join of two int32-ranked kinds: a residue where either is one (at least every int32), else an
/// int32 of the widened range (`widened`).
pub(super) fn integers(left: &Val, right: &Val, widen: Widen<'_>) -> Val {
    let (Some(a), Some(b)) = (left.range(), right.range()) else {
        return INT32;
    };
    match (left, right) {
        (Val::Wrapped(_), _) | (_, Val::Wrapped(_)) => {
            Val::Wrapped(widen.ranges(a, b).join(IntRange::FULL))
        }
        _ => Val::Int(
            widen
                .ranges(a, b)
                .intersect(IntRange::FULL)
                .unwrap_or(IntRange::FULL),
        ),
    }
}

/// The parameters of one run's kind lattice, which every join of its solves reads: the widening stage of the solve
/// under way (`Reach::observe`), the thresholds a widening bound stops at by stage, and whether a join of kinds no
/// other arm meets boxes into a dynamic word (`dynamic::joined`).
#[derive(Debug)]
pub(in crate::aot::residual) struct Lattice {
    stage: std::cell::Cell<Widening>,
    /// Sorted, by `Widening` stage: every int32 constant of the program, the ones it compares a value with
    /// (`compared_constants`), none.
    thresholds: [Vec<i64>; WIDENING_STAGES],
    boxes: std::cell::Cell<bool>,
    /// Whether a join of the solve under way widened a range, which its reads note (`reuse::Reads::widened`).
    widened: std::cell::Cell<bool>,
}

impl Lattice {
    /// The lattice of a run over `program`: its thresholds, the first widening stage, and joins that do not box.
    pub(in crate::aot::residual) fn of(program: &ResidualProgram) -> Self {
        Self {
            stage: std::cell::Cell::new(Widening::Every),
            thresholds: thresholds(program),
            boxes: std::cell::Cell::new(false),
            widened: std::cell::Cell::new(false),
        }
    }

    /// Whether a join widened a range since the last call, which starts the count again.
    pub(in crate::aot::residual) fn take_widened(&self) -> bool {
        self.widened.replace(false)
    }

    /// The widening stage of the solve under way.
    pub(in crate::aot::residual) fn stage(&self) -> Widening {
        self.stage.get()
    }

    /// Sets the widening stage of the solves that follow.
    pub(in crate::aot::residual) fn set_stage(&self, stage: Widening) {
        self.stage.set(stage);
    }

    /// Whether joins box (`dynamic::joined`): only once copies cannot make the kinds agree (`analyze_copies`), so a
    /// program the copies make monomorphic keeps its unboxed kinds.
    pub(in crate::aot::residual) fn boxes(&self) -> bool {
        self.boxes.get()
    }

    /// Makes the joins of the solves that follow box.
    pub(in crate::aot::residual) fn admit_boxes(&self) {
        self.boxes.set(true);
    }
}

/// How a join meets two ranges in its run's lattice: widened at a forward point (`widened`), widened at a loop's head
/// (`head_widened`), or their hull (`IntRange::join`).
#[derive(Clone, Copy)]
pub(in crate::aot::residual) struct Widen<'l> {
    lattice: &'l Lattice,
    meet: Meet,
}

#[derive(Clone, Copy, PartialEq)]
enum Meet {
    Widened,
    Head,
    Hull,
}

impl<'l> Widen<'l> {
    /// The widening join of `lattice` (`widened`).
    pub(in crate::aot::residual) fn widened(lattice: &'l Lattice) -> Self {
        Self {
            lattice,
            meet: Meet::Widened,
        }
    }

    /// The join at a loop's head (`head_widened`).
    pub(in crate::aot::residual) fn head(lattice: &'l Lattice) -> Self {
        Self {
            lattice,
            meet: Meet::Head,
        }
    }

    /// The join that rounds no bound out (`IntRange::join`).
    pub(in crate::aot::residual) fn hull(lattice: &'l Lattice) -> Self {
        Self {
            lattice,
            meet: Meet::Hull,
        }
    }

    /// The join of the ranges `a` and `b`.
    pub(in crate::aot::residual) fn ranges(self, a: IntRange, b: IntRange) -> IntRange {
        match self.meet {
            Meet::Hull => a.join(b),
            Meet::Widened => widened_in(a, b, self.lattice, self.lattice.stage()),
            Meet::Head => widened_in(
                a,
                b,
                self.lattice,
                self.lattice.stage().max(Widening::Compared),
            ),
        }
    }

    /// The join of the kinds `a` and `b` (`Val::merged`).
    pub(in crate::aot::residual) fn kinds(self, a: &Val, b: &Val) -> Val {
        a.merged(b, self)
    }

    /// Whether the join boxes kinds no other arm meets (`Lattice::boxes`).
    pub(in crate::aot::residual) fn boxes(self) -> bool {
        self.lattice.boxes()
    }
}

/// A widening join (`Widen::widened`) of `a`, what a point held, and `b`, what reaches it now: `a` where it holds `b`, else their hull with each
/// bound that grew moved out to the nearest program constant past it, or else to an end of a two's complement width of
/// twice its bits (`-2^bits` below, `2^bits - 1` above; 0 where the bound stays on its side of 0; within int32 where it
/// was), so a chain of joins (a loop's, or a counter field's across rounds) ends within the constants plus five steps.
/// A comparison narrows a widened index again where it is tested (`ops::bounded`), and a forward join keeps that
/// (`Val::hull`).
///
/// At a loop's head (`Widen::head`, a back edge's join, `propagate`): a counter's climb there stops only at the constants
/// the program compares with, where its test narrows it again (`ops::bounded`), not at every constant on its way, each
/// of which cost the solve another walk of the loop's body (raytrace's compile: 1.60G Ir to 1.16G).
fn widened_in(a: IntRange, b: IntRange, lattice: &Lattice, stage: Widening) -> IntRange {
    if a.contains(b) {
        return a;
    }
    lattice.widened.set(true);
    let hull = a.join(b);
    let (low, high) = thresholds_around(&lattice.thresholds[stage as usize], hull);
    IntRange {
        min: widened_min(a.min, hull.min, low),
        max: widened_max(a.max, hull.max, high),
    }
}

/// The power of two a widened bound starts from: 2^0.
const FIRST_POWER: i64 = 1;
/// The factor by which a widened bound's bit length grows per join round.
const WIDTH_GROWTH: u32 = 2;

/// The power of two past the magnitude `bound` at twice its bit length, saturating: a chain of joins doubles the bits
/// a round, so it reaches int32's end within five rounds where the bits a round would take thirty-one.
fn width(bound: i64) -> i64 {
    FIRST_POWER
        .checked_shl(WIDTH_GROWTH * (u64::BITS - bound.unsigned_abs().leading_zeros()))
        .filter(|power| *power > 0)
        .unwrap_or(i64::MAX)
}

/// The widening thresholds around a hull (`widened`): the highest of the run's at or below its `min` (and at least 0),
/// and the lowest at or above its `max` (and above 0).
fn thresholds_around(thresholds: &[i64], hull: IntRange) -> (Option<i64>, Option<i64>) {
    (
        thresholds
            .iter()
            .rev()
            .copied()
            .find(|t| *t <= hull.min && *t >= 0),
        thresholds
            .iter()
            .copied()
            .find(|t| *t >= hull.max && *t > 0),
    )
}

/// The widened lower bound of a join whose hull's `min` is `hull_min`, of an operand whose is `a_min`: the operand's
/// own where it holds, else the nearest threshold at or below it, else a power of two's end.
fn widened_min(a_min: i64, hull_min: i64, low: Option<i64>) -> i64 {
    match hull_min {
        min if min == a_min => min,
        min if min >= 0 => low.unwrap_or(0),
        min => (min + 1)
            .checked_neg()
            .map_or(i64::MIN, |magnitude| -width(magnitude))
            .max(if min >= IntRange::FULL.min {
                IntRange::FULL.min
            } else {
                i64::MIN
            }),
    }
}

/// The widened upper bound of a join whose hull's `max` is `hull_max`, of an operand whose is `a_max`: the operand's
/// own where it holds, 0 where the hull stays at or below 0, else the nearest threshold above it, else a power of two's end.
fn widened_max(a_max: i64, hull_max: i64, high: Option<i64>) -> i64 {
    match hull_max {
        max if max == a_max => max,
        max if max <= 0 => 0,
        max => high
            .filter(|t| *t < width(max).saturating_sub(1))
            .unwrap_or_else(|| width(max).saturating_sub(1))
            .min(if max <= IntRange::FULL.max {
                IntRange::FULL.max
            } else {
                i64::MAX
            }),
    }
}

/// The join of two strings built of the same pieces: each value piece of the join of its kinds
/// (one `+` operand reached with a constant's kind on one path and a wider one on another).
pub(super) fn concat(a: &[Piece], b: &[Piece], widen: Widen<'_>) -> Val {
    let joined: Option<Vec<Piece>> = a
        .iter()
        .zip(b)
        .map(|pair| match pair {
            (Piece::Text(x), Piece::Text(y)) if x == y => Some(Piece::Text(x.clone())),
            (
                Piece::Value { pc, side, kind: x },
                Piece::Value {
                    pc: other_pc,
                    side: other_side,
                    kind: y,
                },
            ) if pc == other_pc && side == other_side => Some(Piece::Value {
                pc: *pc,
                side: *side,
                kind: x.join(y, widen.lattice),
            })
            .filter(|piece| !matches!(piece, Piece::Value { kind: Val::Top, .. })),
            _ => None,
        })
        .collect();
    joined.map_or(Val::Top, |pieces| Val::Concat(pieces.into()))
}

/// The join of two integer values one of which is an `Integer`: their hull, widened as the int32 joins are and then to
/// every integral binary64 (`integral::widened`), which bounds the chain of joins. `None` unless both are integers and
/// one is an `Integer`.
pub(super) fn integer_hull(left: &Val, right: &Val, widen: Widen<'_>) -> Option<Val> {
    let integral = matches!(left, Val::Integer(_)) || matches!(right, Val::Integer(_));
    let (a, b) = (left.integer()?, right.integer()?);
    if !integral {
        return None;
    }
    Some(Val::Integer(crate::aot::residual::integral::widened(
        widen.ranges(a, b),
        a,
        b,
    )))
}

/// The lesser of two binary64s in the total order, where `-0` is below `+0` (`f64::min` leaves the zeros' order open).
pub(in crate::aot::residual) fn total_min(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_gt() { b } else { a }
}

/// The greater of two binary64s in the total order (`total_min`).
pub(in crate::aot::residual) fn total_max(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_lt() { b } else { a }
}

/// The join of an int32 kind and `undefined` or `null` (or an `Optional`): an `Optional` of the widened range,
/// `null` among its values where either may be `null`; `None` where neither side may be absent or one is no int32.
pub(super) fn optional(left: &Val, right: &Val, widen: Widen<'_>) -> Option<Val> {
    // A part's int32 range (none for an absent value), whether it may be absent, and whether it may be `null`.
    let part = |kind: &Val| match kind {
        Val::Int(_) | Val::Below(..) | Val::Length(_) => Some((kind.range(), false, false)),
        Val::Optional(range, null) => Some((Some(*range), true, *null)),
        Val::Undefined => Some((None, true, false)),
        Val::Null | Val::Nullish(None) => Some((None, true, true)),
        _ => None,
    };
    let ((a, a_absent, a_null), (b, b_absent, b_null)) = (part(left)?, part(right)?);
    if !a_absent && !b_absent {
        return None;
    }
    let range = match (a, b) {
        (Some(a), Some(b)) => widen.ranges(a, b).intersect(IntRange::FULL)?,
        (Some(range), None) | (None, Some(range)) => range,
        (None, None) => return None,
    };
    Some(Val::Optional(range, a_null || b_null))
}

/// The join of a binary64 Number (or an int32 kind) and `undefined` or `null`, one of which is absent where the other is a
/// Number: a `NumberOptional`, `null` among its values where either may be. `None` where neither side may be absent,
/// or both are int32s (`optional`'s).
pub(super) fn number_optional(left: &Val, right: &Val) -> Option<Val> {
    // A part's whether it may be absent, and whether it may be `null`; `None` for a kind that is no Number.
    let part = |kind: &Val| match kind {
        Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Int(_)
        | Val::Below(..)
        | Val::Length(_) => Some((false, false)),
        Val::NumberOptional(null) | Val::Optional(_, null) => Some((true, *null)),
        Val::Undefined => Some((true, false)),
        Val::Null | Val::Nullish(None) => Some((true, true)),
        _ => None,
    };
    let ((a_absent, a_null), (b_absent, b_null)) = (part(left)?, part(right)?);
    let numeric =
        |kind: &Val| kind.rank() == Some(RANK_NUMBER) || matches!(kind, Val::NumberOptional(_));
    ((a_absent || b_absent) && (numeric(left) || numeric(right)))
        .then_some(Val::NumberOptional(a_null || b_null))
}

/// The most functions a closure set holds: its word's tag bits' (`closed_code::CLOSURE_TAG_MASK`), 0 for none.
pub(super) const MOST_CLOSURES: usize = TAG_LIMIT as usize;

/// The join of two closure kinds of which neither is the other's: the set of both's functions, maybe `null` where
/// either may be; `Top` past `MOST_CLOSURES`.
pub(super) fn closures(left: &Val, right: &Val) -> Val {
    let ((a, a_null), (b, b_null)) = (
        left.closures().unwrap_or((Ids::Empty, false)),
        right.closures().unwrap_or((Ids::Empty, false)),
    );
    let mut functions: Vec<u32> = a.iter().chain(b.iter()).copied().collect();
    functions.sort_unstable();
    functions.dedup();
    if functions.len() > MOST_CLOSURES {
        return Val::Top;
    }
    Val::Closures(functions.into(), a_null || b_null)
}
