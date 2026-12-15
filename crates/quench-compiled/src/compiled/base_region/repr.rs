use super::*;
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled::lane_types::OperandClass;
use quench_runtime::typed_ir::{Rep, Type};
use std::convert::Infallible;

pub mod fixpoint;
use fixpoint::{RepFacts, fixpoint, raise};

/// The representation of each web, by its number: `None` is unseen (a web no writer reaches), else
/// how its values are held. A register takes the widest of what its writers produce.
pub type Reprs = Vec<Option<Rep>>;

/// Whether a representation is seen and at least as wide as `bound`, by `Rep::numeric_rank`.
fn at_least(have: Option<Rep>, bound: Rep) -> bool {
    have.is_some_and(|have| have.numeric_rank() >= bound.numeric_rank())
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
    let rounds = matches!(kind, Kind::Floor | Kind::Ceil | Kind::Trunc | Kind::Round)
        && at_least(operands, Rep::Int32);
    let absolute = kind == Kind::Abs && operands == Some(Rep::Int32);
    ((rounds || absolute) && !widened).then_some(Rep::Int32)
}

/// The representation of an arithmetic or math kind's result over its operands' representation (`widened`: the operands
/// were widened to Numbers past their int32 speculation).
fn arithmetic_repr(
    kind: Kind,
    operands: Option<Rep>,
    widened: bool,
) -> Option<Rep> {
    match kind {
        Kind::Neg | Kind::Sqrt | Kind::Floor | Kind::Ceil | Kind::Trunc => Some(Rep::Float64),
        Kind::Abs | Kind::Round | Kind::Min | Kind::Max | Kind::Fround | Kind::Sign | Kind::Div => {
            Some(Rep::Float64)
        }
        Kind::Imul | Kind::Clz32 => Some(Rep::Int32),
        Kind::Move | Kind::Const => operands,
        Kind::Add | Kind::Sub | Kind::AddNoOverflow | Kind::SubNoOverflow => sum(operands, widened),
        Kind::Mul | Kind::Rem => sum(operands, widened),
        Kind::Not | Kind::Lt | Kind::Le | Kind::Gt | Kind::Ge | Kind::Eq | Kind::Ne => plain(widened),
        Kind::Shl | Kind::Shr | Kind::UShr | Kind::And | Kind::Or | Kind::Xor => plain(widened),
        Kind::Jump | Kind::JumpPoll | Kind::Guard | Kind::Unbox | Kind::UnboxInt => plain(widened),
        Kind::TagInit | Kind::Spill | Kind::JumpWatch | Kind::Poll => plain(widened),
        Kind::JumpTrue | Kind::JumpFalse | Kind::IntCase | Kind::BitTest => plain(widened),
        Kind::NullishEq | Kind::NullishNe | Kind::BoolTrue | Kind::BoolFalse => plain(widened),
        Kind::JumpTrueNullishOrFalse | Kind::JumpFalseNullishOrFalse | Kind::NotNullishOrFalse => plain(widened),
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
fn plain(widened: bool) -> Option<Rep> {
    Some(if widened { Rep::Tagged } else { Rep::Int32 })
}

/// Whether a site's feedback declines its int32 step: its kinds are not those its class speculates.
fn declines(kinds: Option<&OperandKinds>) -> bool {
    kinds.is_some_and(|kinds| !selected(kinds.class()).speculates())
}

/// Whether row `k` is widened: its index is among `widened` (the rows whose int32 speculation failed, by
/// `widened_rows`), recorded as declining its int32 step (`kinds`, its site's), or a loaded value among widened ones.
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
    let observed = seen
        .get(register.index())
        .copied()
        .unwrap_or(Type::ANY);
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
struct Feedback<'a> {
    span: &'a Span<'a>,
    decoded: &'a [Decoded],
    widened: &'a [usize],
    kinds: &'a [Option<OperandKinds>],
    /// Whether one loaded value that left for its int32 speculation widens every loaded value at once: the next
    /// compile need not discover them one leave at a time.
    loads_widened: bool,
    webs: &'a Webs,
    /// Each web's entry representation (`entry_repr`).
    entry: Vec<Option<Rep>>,
}

impl<'a> Feedback<'a> {
    /// The facts of `decoded`'s rows, entered with the types the compile observed (`seen`; dead at the header: none yet).
    fn new(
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
        Self {
            span,
            decoded,
            widened,
            kinds,
            loads_widened: loads_widened(decoded, widened, kinds),
            webs,
            entry,
        }
    }

    /// One row's share of a round: its `also` and its destination take the representation their values need.
    /// Whether either moved up is the round's change.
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
            let loads = self.loads_widened && row.heap.is_some();
            let widened = row_widened(self.widened, k, loads, site);
            result_repr(row, reprs, widened, numbers)
        };
        let dst_moved = raise(&mut reprs[dst.index()], result)?;
        Ok(also_moved || dst_moved)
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

/// Raises a row's `also` to a tagged word, where it is not one already. Whether it was raised is the change.
fn settle_also(row: &Decoded, reprs: &mut [Option<Rep>]) -> bool {
    let Some(also) = row
        .also
        .filter(|also| !at_least(reprs[also.index()], Rep::Tagged))
    else {
        return false;
    };
    reprs[also.index()] = Some(Rep::Tagged);
    true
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

/// Whether `row` is a generic `+` whose site met a string (`Variant::Concat`): its result is a tagged word, a string
/// or a Number the step helper writes where the fast arm misses (`plan::concat_run`).
fn concat_site(row: &Decoded, kinds: Option<&OperandKinds>) -> bool {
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

/// The wider of two representations, where `None` is unseen and joins as nothing does (`Rep::join`).
fn widest(a: Option<Rep>, b: Option<Rep>) -> Option<Rep> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Rep::join(a, b)),
        (rep, None) | (None, rep) => rep,
    }
}

/// Whether a representation is seen and at least as wide as `bound`, by `Rep::numeric_rank`.
fn at_least(operands: Option<Rep>, bound: Rep) -> bool {
    operands.is_some_and(|rep| rep.numeric_rank() >= bound.numeric_rank())
}
