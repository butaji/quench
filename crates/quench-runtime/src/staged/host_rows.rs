//! The rows a host operation declares (`Host::function_row`): the case of its calls a staged
//! row decides before the host's own steps run. Every tier runs the row from here, so a
//! specializer that proves a call site's arguments takes the declared operation alone, and an
//! image links only it, not the steps the row leaves to.

const SIGN: u64 = 1 << (u64::BITS - 1);
const FRACTION: u32 = f64::MANTISSA_DIGITS - 1;

mod grammar;
pub(crate) mod spelling;
pub use grammar::{Grammar, NumberGrammar, NumberOr};

use super::Stage;
use super::concrete_projection::concrete_projection;
use quench_facts::thrown::{Caught, Thrown};
use super::value::{Kind, is_kind};
use crate::Value;
#[cfg(not(stencil_build))]
use super::program_set::{ProgramSet};
use quench_facts::ids::{TextId};

/// Preserve the integer subtype until the consumer chooses its representation.
#[derive(Clone, Copy, Debug)]
pub enum ParsedNumber {
    Int(i64),
    Float(f64),
}

pub const I64_MIN_F64: f64 = -9223372036854775808.0;
pub const I64_BOUND_F64: f64 = 9223372036854775808.0;

pub fn float_as_exact_i64(f: f64) -> Option<i64> {
    if f.is_finite() && f.fract() == 0.0 && (I64_MIN_F64..I64_BOUND_F64).contains(&f) {
        Some(f as i64)
    } else {
        None
    }
}

/// Unary operations with a declared integer or floating result subtype.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExactUnary {
    Abs,
    Floor,
    Ceil,
    Sqrt,
    Sin,
    Cos,
}

impl ExactUnary {
    pub fn from_intrinsic(intrinsic: crate::HostIntrinsic) -> Option<Self> {
        use crate::HostIntrinsic;
        match intrinsic {
            HostIntrinsic::FloatSin => Some(Self::Sin),
            HostIntrinsic::FloatCos => Some(Self::Cos),
            HostIntrinsic::FloatSqrt => Some(Self::Sqrt),
            HostIntrinsic::ExactAbs => Some(Self::Abs),
            HostIntrinsic::ExactFloor => Some(Self::Floor),
            HostIntrinsic::ExactCeil => Some(Self::Ceil),
            _ => None,
        }
    }

    pub fn apply(self, number: ParsedNumber) -> ParsedNumber {
        use super::math::{FloatUnary, unary};
        let apply = |op, x: f64| {
            let mut stage = super::Concrete::new();
            f64::from_bits(unary(&mut stage, op, x.to_bits()))
        };
        use ParsedNumber::{Float, Int};
        match (self, number) {
            (Self::Abs, Int(n)) => Int(n.wrapping_abs()),
            (Self::Floor | Self::Ceil, Int(_)) => number,
            (Self::Sin, x) => Float(x.float().sin()),
            (Self::Cos, x) => Float(x.float().cos()),
            (Self::Sqrt, x) => Float(apply(FloatUnary::Sqrt, x.float())),
            (Self::Abs, Float(n)) => Float(apply(FloatUnary::Abs, n)),
            (round, Float(n)) => {
                let op = if round == Self::Floor { FloatUnary::Floor } else { FloatUnary::Ceil };
                let f = apply(op, n);
                float_as_exact_i64(f).map_or(Float(f), Int)
            }
        }
    }
}

impl ParsedNumber {
    /// Convert only after the consumer has chosen floating semantics.
    pub fn float(self) -> f64 {
        match self {
            Self::Int(n) => n as f64,
            Self::Float(n) => n,
        }
    }

    pub(super) fn immediate(self) -> Option<Value> {
        match self {
            Self::Int(n) => Some(Value::integer(i32::try_from(n).ok()?)),
            Self::Float(n) => Some(Value::from_float_bits64(n.to_bits())),
        }
    }
}

/// A pure grammar over text, shared with the concrete host. A declaration
/// has static identity, independent of compiler function merging.
#[derive(Debug)]
pub enum NumberParser {
    /// The concrete parser and the dynamic row share this grammar.
    Staged(&'static NumberGrammar),
    /// A host without a staged row can only fold known input.
    Literal(fn(&str) -> Option<ParsedNumber>),
}

impl PartialEq for NumberParser {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self, other)
    }
}

impl Eq for NumberParser {}

impl core::hash::Hash for NumberParser {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        core::ptr::hash(self, state);
    }
}

impl NumberParser {
    /// With no radix, the first argument alone decides the result.
    pub fn default_argument<'a, T>(&self, args: &'a [T], absent: impl FnOnce(&T) -> bool) -> Option<&'a T> {
        if let Some(base) = args.get(1) && !absent(base) {
            return None;
        }
        args.first()
    }

    pub fn parse(&self, text: &str) -> Option<ParsedNumber> {
        match self {
            Self::Staged(grammar) => grammar.scan_number(text.as_bytes(), None).map(|(n, _)| n),
            Self::Literal(parse) => parse(text),
        }
    }

    /// Only values the frame can materialize exactly can replace a call.
    pub(super) fn immediate(&self, text: &str) -> Option<Value> {
        match self.parse(text) {
            Some(number) => number.immediate(),
            None => Some(Value::UNDEFINED),
        }
    }
}

/// The position `select(n, ...)` starts its values at, over `count` values. `n` is one-based and a
/// negative `n` counts back from the last value. `None` where Lua raises (`n` resolves below the first
/// value); past the last value the window is empty.
pub fn rest_window_start(n: i64, count: usize) -> Option<usize> {
    let len = i64::try_from(count).ok()?;
    let resolved = if n < 0 { len + n + 1 } else { n };
    if resolved < 1 {
        return None;
    }
    Some(usize::try_from(resolved - 1).unwrap_or(count).min(count))
}

/// A call window ends with the previous call's primary word. A zero-result
/// call has a placeholder there. All other results follow in a second slice.
/// No primary register means the intrinsic cannot consume this window.
pub(super) fn trailing_window(width: usize, returns: u32) -> Option<usize> {
    let prefix = width.checked_sub(1)?;
    Some(if returns == 0 { prefix } else { width })
}

/// The same two ranges for rooted host arguments and unrooted VM words.
#[inline]
pub fn trailing_returns<'a, T>(
    args: &'a [T],
    returns: u32,
    extra: &'a [T],
) -> Option<(&'a [T], &'a [T])> {
    let width = trailing_window(args.len(), returns)?;
    Some((&args[..width], if returns == 0 { &[] } else { extra }))
}

/// A binding as installed by the host, including its owning global table.
pub type MethodVisitor<'a> = dyn FnMut(&'static str, &'static str, crate::HostFunctionId) + 'a;

/// Select an original argument using the host's strict comparison.
/// Ties keep the earlier argument, including its representation.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Extremum {
    Min,
    Max,
}

impl Extremum {
    /// The caller establishes that the first argument exists. A comparison
    /// may raise at runtime or lack sufficient proof during specialization.
    pub fn winner<E>(self, count: usize, mut greater: impl FnMut(usize, usize) -> Result<bool, E>) -> Result<usize, E> {
        let mut best = 0;
        for candidate in 1..count {
            let take = match self {
                Self::Min => greater(best, candidate)?,
                Self::Max => greater(candidate, best)?,
            };
            if take {
                best = candidate;
            }
        }
        Ok(best)
    }
}

/// A row a host operation may declare.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum HostRow {
    Extremum(Extremum),
    ExactUnary(ExactUnary),
    /// The prefix followed by all results of the previous call, as an
    /// argument array (HostIntrinsic::PackTrailingReturns).
    PackTrailingReturns,
    /// Raw table writes starting at the supplied index, one per actual result.
    AppendTrailing,
    /// Consume the first extra result, or nil for a shorter window.
    TakeFirstExtraReturn,
    /// Transfer to the active exception handler.
    Raise,
    /// Return the entire argument window.
    ReturnMulti,
    /// Return the prefix followed by all results of the previous call.
    ReturnTrailing,
    /// A single literal text instantiates its parentless bytecode body.
    LiteralChunk,
    /// Return the argument window if its first value is neither false nor nil.
    ReturnMultiIfFirstHolds,
    /// Two tables. The second supplies the first's metadata and the call
    /// returns the first. A sole table-valued index hook delegates reads.
    SetDescriptor { index: &'static str },
    /// With no radix, numbers pass through and text parses to a number
    /// or undefined. An explicit nil argument yields undefined.
    ParseNumber(&'static NumberParser),
    /// A single ASCII string writes its bytes and a newline and returns
    /// undefined. Other arities and conversions remain the callback's.
    AsciiLine,
    /// Also accepts a single signed integer in decimal form. Multiple
    /// arguments retain the host's own separator and conversion rules.
    AsciiOrIntegerLine,
    /// A text writer: a call whose arguments past the first `bound` (the ones a bound method
    /// passes) are all strings is first a call of host operation `plain`, with the same
    /// arguments, which writes them as text and answers `undefined`, or answers `false` for a
    /// call it leaves to the operation's own steps; any other call runs those steps.
    PlainText { bound: u8, plain: u32 },
}

impl HostRow {
    /// The VM intrinsic determines which result channel this operation
    /// observes, independently of the host's binding name.
    #[cfg(not(stencil_build))]
    pub fn result_channel(intrinsic: crate::HostIntrinsic) -> Option<Self> {
        use crate::HostIntrinsic;
        Some(match intrinsic {
            HostIntrinsic::ReturnMulti => Self::ReturnMulti,
            HostIntrinsic::ReturnMultiIfFirstHolds => Self::ReturnMultiIfFirstHolds,
            HostIntrinsic::PackTrailingReturns => Self::PackTrailingReturns,
            HostIntrinsic::TakeFirstExtraReturn => Self::TakeFirstExtraReturn,
            HostIntrinsic::FloatSin | HostIntrinsic::FloatCos |
            HostIntrinsic::FloatSqrt | HostIntrinsic::ExactFloor |
            HostIntrinsic::ExactCeil | HostIntrinsic::ExactAbs |
            HostIntrinsic::TakeExtraReturns | HostIntrinsic::RawNext |
            HostIntrinsic::SequenceConcatOneBased |
            HostIntrinsic::SequenceAppendOneBased |
            HostIntrinsic::SequenceRemoveOneBased |
            HostIntrinsic::SequenceUnpackOneBased |
            HostIntrinsic::StringSliceOneBased |
            HostIntrinsic::FloatRemainderTruncated | HostIntrinsic::FloatSplit |
            HostIntrinsic::RestCount | HostIntrinsic::RestFrom |
            HostIntrinsic::StringLen | HostIntrinsic::StringFind |
            HostIntrinsic::StringByte | HostIntrinsic::StringChar | HostIntrinsic::StringRep |
            HostIntrinsic::StringMatch | HostIntrinsic::StringGmatch | HostIntrinsic::StringGsub |
            HostIntrinsic::StringFormat |
            HostIntrinsic::SetMetaDescriptor => return None,
        })
    }

    /// The plain line case shared by host callbacks and specialization.
    pub fn ascii_line<T>(self, args: &[T], ascii: impl FnOnce(&T) -> bool) -> bool {
        matches!(self, Self::AsciiLine | Self::AsciiOrIntegerLine)
            && matches!(args, [text] if ascii(text))
    }

    /// The kinds a call of this operation throws out of itself, where the row does not resolve the call. A row
    /// that coerces its arguments raises a Text error for an argument it cannot convert; `error` raises any value;
    /// `assert` raises its message, which may be any value. A row that only moves or returns values throws nothing.
    pub fn throws(self) -> Caught {
        match self {
            Self::Extremum(_) | Self::ExactUnary(_) => Caught::of(Thrown::Text),
            Self::PackTrailingReturns | Self::AppendTrailing | Self::TakeFirstExtraReturn => Caught::NONE,
            Self::ReturnMulti | Self::ReturnTrailing => Caught::NONE,
            Self::Raise | Self::ReturnMultiIfFirstHolds => Caught::ALL,
            Self::LiteralChunk | Self::SetDescriptor { .. } | Self::ParseNumber(_) => Caught::of(Thrown::Text),
            Self::AsciiLine | Self::AsciiOrIntegerLine | Self::PlainText { .. } => Caught::of(Thrown::Text),
        }
    }
}

/// Admits `HostRow::PlainText`: every argument word is a direct string reference (the one
/// encoding of a string), else leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn admit_plain_text<S: Stage>(
    stage: &mut S,
    arguments: impl Iterator<Item = S::Word>,
    miss: S::Miss,
) -> Option<()> {
    for argument in arguments {
        let string = is_kind(stage, argument, Kind::DirectString);
        stage.guard(string, miss)?;
    }
    Some(())
}

concrete_projection!(
    /// The host operation a call declaring `row` makes first with `arguments`, when the row admits
    /// them: it answers `false` for a call it leaves to the declaring operation's own steps.
    #[inline]
    pub fn concrete_plain(row: Option<HostRow>, arguments: &[Value]) -> Option<u32> => plain_text_of, direct
);

/// `HostRow::PlainText` admitted on `arguments` past its bound: its plain operation, on `Concrete`.
#[inline]
fn plain_text_of(row: Option<HostRow>, arguments: &[Value]) -> Option<u32> {
    let Some(HostRow::PlainText { bound, plain }) = row else {
        return None;
    };
    let words = arguments
        .iter()
        .skip(usize::from(bound))
        .map(|value| value.to_bits());
    admit_plain_text(&mut super::Concrete::new(), words, ()).map(|()| plain)
}

#[cfg(not(stencil_build))]
#[cold]
/// The global function of file `file` compiled for the chunk of literal text `text` (a text id of
/// `set`): the closure runtime `load(text)` answers, its `_ENV` the realm's global table.
pub fn literal_chunk(set: &ProgramSet<'_>, file: usize, text: TextId) -> Option<u32> {
    let text = set.text_of(text)?;
    let program = set.program(file);
    (0..program.function_count())
        .find(|&index| {
            let function = program.function(index);
            function.parent.is_none()
                && function.name.and_then(|atom| program.atoms.get(atom.index())) == Some(text)
        })
        .map(|index| set.global(file, index as u32))
}
