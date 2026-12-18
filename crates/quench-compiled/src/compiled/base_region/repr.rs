use super::*;
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled::lane_types::OperandClass;
use quench_runtime::typed_ir::{Rep, Type};

pub mod feedback;
pub mod fixpoint;
use feedback::Feedback;
use fixpoint::fixpoint;

/// The representation of each web, by its number: `None` is unseen (a web no writer reaches), else
/// how its values are held. A register takes the widest of what its writers produce.
pub type Reprs = Vec<Option<Rep>>;

/// Whether a representation is seen and at least as wide as `bound`, by the order of `Rep`.
pub(super) fn at_least(have: Option<Rep>, bound: Rep) -> bool {
    have.is_some_and(|have| have >= bound)
}

/// The wider of two representations, where `None` (unseen) is narrower than any.
fn widest(a: Option<Rep>, b: Option<Rep>) -> Option<Rep> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Rep::join(a, b)),
        (rep, None) | (None, rep) => rep,
    }
}

pub fn operand_repr(
    reprs: &[Option<Rep>],
    source: Option<Source>,
) -> Option<Rep> {
    match source {
        Some(Source::Register(register)) => reprs
            .get(register.index())
            .copied()
            .unwrap_or(Some(Rep::Tagged)),
        Some(Source::Constant(word)) if word >> HALF == INT_HIGH => Some(Rep::Int32),
        Some(Source::Constant(_)) => Some(Rep::Float64),
        Some(Source::Value(_)) => Some(Rep::Tagged),
        None => None,
    }
}

/// The variant of row a site gets, chosen from its operand feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// The int32-speculating row: guards int32 operands, exits at the PC on any other.
    Int32,
    /// The double row: takes Numbers, ints converted; exits at the PC on any other operand.
    Double,
    /// The string-concatenation row, whose both operands are guarded as strings.
    Concat,
    /// The generic row, whose guard exits at the PC for anything but Numbers.
    Generic,
}

impl Variant {
    pub fn speculates(self) -> bool {
        self == Self::Int32
    }
}

/// The variant of each feedback class: a site never declined takes the int32 row it was
/// compiled with, the lattice's higher classes the wider rows.
const SELECTION: [(OperandClass, Variant); 4] = [
    (OperandClass::Unseen, Variant::Int32),
    (OperandClass::Int32, Variant::Int32),
    (OperandClass::Number, Variant::Double),
    (OperandClass::Any, Variant::Generic),
];

/// The kinds whose generic site becomes its concatenation variant once it has met a string.
const STRING_VARIANTS: [(Kind, Variant); 1] = [(Kind::Add, Variant::Concat)];

fn selected(class: OperandClass) -> Variant {
    SELECTION
        .iter()
        .find(|(candidate, _)| *candidate == class)
        .map_or(Variant::Generic, |(_, variant)| *variant)
}

/// The variant of the row of `kind` at a site with `kinds`.
pub fn variant_of(kind: Kind, kinds: Option<&OperandKinds>) -> Variant {
    // A no-overflow row's operands are int32s by proof: it never meets a string (no Concat) or a double.
    if matches!(kind, Kind::AddNoOverflow | Kind::SubNoOverflow) {
        return Variant::Int32;
    }
    let Some(kinds) = kinds else {
        return Variant::Int32;
    };
    match selected(kinds.class()) {
        Variant::Generic if kinds.has_string() => STRING_VARIANTS
            .iter()
            .find(|(candidate, _)| *candidate == kind)
            .map_or(Variant::Generic, |(_, variant)| *variant),
        variant => variant,
    }
}

/// The representation of a heap row's result: a tagged word unless it reads a Number, then an
/// int32 (a double once widened).
fn heap_repr(numbers: bool, widened: bool) -> Option<Rep> {
    match (numbers, widened) {
        (false, _) => Some(Rep::Tagged),
        (true, false) => Some(Rep::Int32),
        (true, true) => Some(Rep::Float64),
    }
}

/// The representation a row's result needs: a step's result is whatever the interpreter's
/// operation wrote, a tagged word, as is a logical negation's boolean; a Number negation gives a
/// double (an int32 zero negates to `-0`); a division, a double operand or a `widened` row (its int32
/// speculation failed) gives a double; a bitwise row an int32 unless widened.
pub fn result_repr(
    row: &Decoded,
    reprs: &[Option<Rep>],
    widened: bool,
    numbers: bool,
) -> Option<Rep> {
    if row.step.is_some() {
        return Some(Rep::Tagged);
    }
    if let Some(heap) = row.heap {
        return if heap.yields_tagged() {
            Some(Rep::Tagged)
        } else if heap.yields_double() {
            Some(Rep::Float64)
        } else {
            heap_repr(numbers || read_numbers(row), widened || read_doubles(row))
        };
    }
    kind_repr(
        row.kind,
        widest(operand_repr(reprs, row.a), operand_repr(reprs, row.b)),
        widened,
    )
}

/// Whether a field read's cache site observed only Numbers in its own slot (`own_slot_type`): its
/// row delivers a Number, unboxed where the destination is pinned, and leaves on any other word.
fn read_numbers(row: &Decoded) -> bool {
    matches!(row.heap, Some(Heap::Site | Heap::ThisSite))
        && row
            .slot
            .is_some_and(|ty| ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER))
}

/// Whether that slot also observed a non-int32 Number, so the read delivers a double.
fn read_doubles(row: &Decoded) -> bool {
    read_numbers(row)
        && row
            .slot
            .is_some_and(|ty| !ty.is_subtype(quench_runtime::typed_ir::Type::INT32))
}

/// Keeps each site read's slot-type proof (`Decoded::typed`) only where a row drops a check on it: an inline-cache
/// read (`Decoded::takes_ic_row`) whose slot holds a Number and whose destination is a pinned double, which delivers
/// the word untested (`plan::ic_plan`); or whose slot holds direct objects and whose destination is a frame slot, which
/// the destination's proof after the read relies on (`proofs::typed_object`). A global object's slot read keeps its
/// direct-object proof the same way (`globals::slot_row`). Code that makes a call or a helper step
/// keeps them too: a call that retires the body leaves it at its return (`LaneStatus::Retired`), so no typed read
/// after one runs on a proof the retirement made stale.
///
/// INVARIANT (one fact store): a check the b-jit drops is backed by a fact-store proof and the dependency that keeps it
/// true. The proof is the slot's observed type (`NativeFieldLoad::ty`, the type `Heap::slot_type` maintains on every
/// store), and the dependency is the same one the u-jit's code holds for it (`SlotDependency`, subscribed through
/// `Body::slot_types` as `StableFacts::slots`): a store that widens the slot retires the code, which sets the body's
/// invalidation word before the widening write lands. A call or helper step that completes or leaves into a retired
/// body returns `LaneStatus::Retired` (`body_call_status`), so no typed read runs on a retired slot's proof.
pub fn keep_typed_reads(homes: &Homes, decoded: &mut [Decoded]) {
    for row in decoded.iter_mut() {
        let place = row.dst.map(|dst| homes.place(dst));
        let kept = match row.typed.map(|dependency| dependency.ty) {
            Some(ty) if ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER) => {
                matches!(place, Some(Place::PinF(_)))
            }
            Some(_) => matches!(place, Some(Place::Mem)),
            None => false,
        };
        let reads = match row.heap {
            Some(Heap::Site) => row.takes_ic_row(),
            Some(Heap::GlobalRead) => row.typed.is_some_and(|dependency| dependency.ty.is_direct_object_family()),
            _ => false,
        };
        if !reads || !kept {
            row.typed = None;
        }
    }
}

/// The representation a non-heap row of `kind` writes, given the greatest representation of its `operands`.
///
/// `Math.floor`, `Math.ceil`, `Math.trunc` and `Math.round` of any Number, and `Math.abs` of an int32,
/// speculate an int32 result, as an int32 `+` does: the row computes through doubles (`math_row`) and its
/// int destination takes the canonical word only where it is an int (`places::put`), else it leaves with
/// nothing written and the leave widens the row, whose next compile writes a double (`-0`, NaN, a value past
/// int32, `Math.abs(-2**31)`). The result then stays an unboxed int32 for the rows that use it (an index, a
/// bitwise operand, an int32 sum), as the interpreter's own Math handlers answer an int word for one.
fn kind_repr(
    kind: Kind,
    operands: Option<Rep>,
    widened: bool,
) -> Option<Rep> {
    if kind == Kind::CountedStep {
        return plain(widened);
    }
    if matches!(kind, Kind::Not | Kind::NotNullishOrFalse) || operands == Some(Rep::Tagged) {
        return Some(Rep::Tagged);
    }
    rounded_repr(kind, operands, widened).or_else(|| arithmetic_repr(kind, operands, widened))
}

/// The representation of a rounding or absolute value of an int32 (or wider) operand, which stays int32 unless widened.
fn rounded_repr(
    kind: Kind,
    operands: Option<Rep>,
    widened: bool,
) -> Option<Rep> {
    let rounds = matches!(
        kind,
        Kind::Floor | Kind::Ceil | Kind::Trunc | Kind::Round | Kind::ExactFloor | Kind::ExactCeil
    ) && at_least(operands, Rep::Int32);
    let absolute = kind == Kind::Abs && operands == Some(Rep::Int32);
    ((rounds || absolute) && !widened).then_some(Rep::Int32)
}

fn exact_value_repr(operands: Option<Rep>, widened: bool) -> Option<Rep> {
    if widened || matches!(operands, Some(Rep::Float64 | Rep::Tagged)) {
        Some(Rep::Tagged)
    } else {
        plain(widened)
    }
}

/// The representation of an arithmetic or math kind's result over its operands' representation (`widened`: the operands
/// were widened to Numbers past their int32 speculation).
fn arithmetic_repr(
    kind: Kind,
    operands: Option<Rep>,
    widened: bool,
) -> Option<Rep> {
    match kind {
        Kind::Neg | Kind::Sqrt | Kind::Floor | Kind::Ceil | Kind::Trunc
        | Kind::Abs | Kind::Round | Kind::Min | Kind::Max | Kind::Fround | Kind::Sign | Kind::Div => {
            Some(Rep::Float64)
        }
        Kind::Imul | Kind::Clz32 => Some(Rep::Int32),
        Kind::Move | Kind::Const => operands,
        Kind::Add | Kind::Sub | Kind::AddNoOverflow | Kind::SubNoOverflow | Kind::Mul | Kind::Rem => {
            sum(operands, widened)
        }
        Kind::ExactDiv | Kind::ExactSqrt => Some(Rep::Tagged),
        Kind::ExactFloor | Kind::ExactCeil => plain(widened),
        Kind::ExactAdd | Kind::ExactSub | Kind::ExactMul | Kind::FloorRem
        | Kind::ExactNeg | Kind::ExactAbs | Kind::ExactMin | Kind::ExactMax
        | Kind::ExactAnd | Kind::ExactOr | Kind::ExactXor | Kind::ExactShl
        | Kind::ExactShr => exact_value_repr(operands, widened),
        _ => plain(widened),
    }
}

/// An int32 `+`-like result: a Number where the operands were widened or one is a Number, else int32.
fn sum(operands: Option<Rep>, widened: bool) -> Option<Rep> {
    if widened || operands == Some(Rep::Float64) {
        Some(Rep::Float64)
    } else {
        Some(Rep::Int32)
    }
}

/// The result of a kind that leaves no Number to speculate: tagged where its operands were widened, else int32.
pub(super) fn plain(widened: bool) -> Option<Rep> {
    Some(if widened { Rep::Tagged } else { Rep::Int32 })
}

/// Whether a site's feedback declines its int32 step: its kinds are not those its class speculates.
pub(super) fn declines(kinds: Option<&OperandKinds>) -> bool {
    kinds.is_some_and(|kinds| !selected(kinds.class()).speculates())
}

/// The representation of every web the region names: the fixed point of its VM feedback (`Feedback`).
pub fn representations(
    span: &Span,
    decoded: &[Decoded],
    (widened, kinds): (&[usize], &[Option<OperandKinds>]),
    seen: &[Type],
    webs: &Webs,
) -> Reprs {
    let facts = Feedback::new(span, decoded, (widened, kinds), seen, webs);
    fixpoint(&facts).unwrap_or_else(|never| match never {})
}

/// Whether `row` is a generic `+` whose site met a string (`Variant::Concat`): its result is a tagged word, a string
/// or a Number the step helper writes where the fast arm misses (`plan::concat_run`).
pub(super) fn concat_site(row: &Decoded, kinds: Option<&OperandKinds>) -> bool {
    row.generic
        && row.kind == Kind::Add
        && row.heap.is_none()
        && row.step.is_none()
        && variant_of(Kind::Add, kinds) == Variant::Concat
}

/// Whether the row takes general (tagged word) semantics: its result or an operand of a
/// relation is no int32.
pub fn is_general(row: &Decoded, reprs: &[Option<Rep>]) -> bool {
    match row.dst {
        Some(dst) => reprs[dst.index()] != Some(Rep::Int32),
        None => {
            at_least(widest(operand_repr(reprs, row.a), operand_repr(reprs, row.b)), Rep::Float64)
        }
    }
}

/// The webs of `repr`, the most named first.
pub fn ranked(
    decoded: &[Decoded],
    reprs: &[Option<Rep>],
    repr: Option<Rep>,
) -> Vec<Register> {
    let mut uses = vec![0usize; reprs.len()];
    for row in decoded {
        for web in row.registers() {
            uses[web.index()] += 1;
        }
    }
    let mut ranked: Vec<(Register, usize)> = (0..reprs.len())
        .filter(|web| uses[*web] > 0 && reprs[*web] == repr)
        .map(|web| (Register::from_raw(web as u16), uses[web]))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    ranked.into_iter().map(|(web, _)| web).collect()
}
