//! What every register holds at every instruction of a residual program (`aot::residual`): a
//! numeric kind, a value the build knows whole (a closure, a text, a host object), or a
//! dynamic edge value (an argument's bytes). Solved forward per function, then across
//! functions until call sites and returns agree. An instruction outside the forms below
//! makes the program not residual, and the compile keeps its engine image.
use super::held::{Held, Ids};
use super::trails::{self, LeTable};
use quench_runtime::bytecode::{
    Constant, Operand, OperandKind, Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::meaning_residual::{
    is_call_opcode, is_construct_opcode, is_define_array_element_opcode, is_forwarding_call_opcode,
    is_jump_opcode, is_load_const_opcode, is_make_closure_opcode, is_return_opcode,
};
use quench_runtime::staged::Operation;
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::ResidualProgram;
use std::rc::Rc;

/// The one array a `Length` and a `Below` hold to: its literal's site, and the frame slot (a register or a local) that
/// held it where its length was read (`ops::holder`). Two arrays of one site are told apart by the slot, which keeps
/// the array until a write of the slot ends the bound (`unbind`); a length read through no slot holds to `UNHELD`,
/// which no read's base matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bound {
    pub(super) site: (u32, u32),
    pub(super) holder: u16,
}

/// The holder of a length read through no frame slot (`Bound`).
pub(super) const UNHELD: u16 = u16::MAX;

/// Ends each bound of `state` that holds to frame slot `slot`, which an instruction rewrites: a `Below` index is then
/// the int32 it is, a `Length` the count it was.
pub(super) fn unbind(state: &mut [Val], slot: usize) {
    if !holds_bounds(slot) {
        return;
    }
    for kind in state.iter_mut() {
        *kind = match kind {
            Val::Below(bound, range) if usize::from(bound.holder) == slot => Val::Int(*range),
            Val::Length(bound) if usize::from(bound.holder) == slot => {
                Val::Int(IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL))
            }
            _ => continue,
        };
    }
}

std::thread_local! {
    /// Each frame slot a bound of the analysis under way was held to (`ops::holder`), as a bitset: a write of any other
    /// slot ends no bound, so it spares the scan of the state (`unbind`). It spans every function, so a bound that
    /// moved to another function's state is still counted.
    static HOLDERS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Notes that a bound holds to frame slot `slot` (`HOLDERS`).
pub(super) fn note_holder(slot: u16) {
    let (word, mask) = bit(usize::from(slot));
    HOLDERS.with(|holders| {
        let mut holders = holders.borrow_mut();
        if holders.len() <= word {
            holders.resize(word + 1, 0);
        }
        holders[word] |= mask;
    });
}

/// Whether a bound may hold to frame slot `slot` (`HOLDERS`, or `UNHELD`, which no slot names but a bound may hold).
fn holds_bounds(slot: usize) -> bool {
    let (word, mask) = bit(slot);
    slot == usize::from(UNHELD)
        || HOLDERS.with(|holders| holders.borrow().get(word).is_some_and(|bits| bits & mask != 0))
}

/// An element key's kind as a read of an array the key may not bound reads it: a `Below` index proves its own array's
/// reads in bounds alone (`trails::in_bounds`), and a `Length` names its own array's end, so of any other array each is
/// the int32 it is.
pub(super) fn index_kind(kind: Val) -> Val {
    match kind {
        Val::Below(..) | Val::Length(_) => Val::Int(kind.range().unwrap_or(IntRange::FULL)),
        kind => kind,
    }
}

/// A register's value at one instruction, ordered by `join`.
/// Which string method cuts a run-time string (`Val::Substring`): `substring`, or `slice` from a start at least 0, where
/// the two agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cut {
    Substring,
    Slice,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Val {
    /// No path has defined it yet.
    Unset,
    Undefined,
    /// A Number that is an int32 in this range (`typed_ir::IntRange`, within int32's): a constant's own, a
    /// mask's `0..=k`, a sum or product no overflow reaches, an int32 a branch proved below another.
    Int(IntRange),
    Number,
    /// A binary64 Number in the closed interval `[low, high]`, in the total order (`-0` below `+0`), whether `-0` is one
    /// of its members (the third flag), and whether NaN is one too (the fourth). An endpoint may be infinite: a
    /// comparison's refinement of an unbounded Number keeps the other bound. It is a Number at run time, the same word;
    /// the bounds and the flags decide what a rounding or a ToInt32 answers (`builtins`, `reals`). Made by `/` of an
    /// int32 range by a nonzero constant (`-0` a quotient only of `0` by a negative divisor), by a constant, and by a
    /// comparison's edge (`reals::narrow`).
    Real(f64, f64, bool, bool),
    /// A binary64 Number that is an integer or an infinity, whose saturating 64-bit conversion lies in this range
    /// (`integral`): the sum, difference or product of integers that may not be NaN (`ops::number`), an index past
    /// int32. Integral already, its element read tests the key by one conversion and the length's unsigned compare
    /// (`closed_code::integer_index`), with no integrality test.
    Integer(IntRange),
    Text(Held<str>),
    Closure(u32),
    Process,
    /// The intrinsic `Math` the global `Math` names: a binding the closed program never writes (a global write is
    /// outside its forms), so the edge proves it once, at init. The fields the program stores on it are its own
    /// (`heap::Facts::statics`, as a closure's).
    Math,
    /// The function `Native` of the intrinsic `Math`, one no store replaced: an edge row of Numbers
    /// (`ops::math_edge`), a Static value the build holds whole.
    MathFunction(Native),
    /// A builtin of the global object (`builtins::global`), answered from its argument kinds (`builtins::call`).
    Builtin(Native),
    /// An intrinsic constructor a global name binds (`ops::INTRINSICS`), a binding the closed program never writes
    /// (as `Math`'s).
    Constructor(Intrinsic),
    /// A Date object `new Date()` built: its time value, which the clock edge read once (`lower::Edge::TimeValue`),
    /// a binary64. A Date is never written here, so the value is the object's whole state; ToPrimitive with hint
    /// number reads it (`ops::numeric`).
    Date,
    Console,
    Log,
    /// `console.log`'s own `bind`: what it returns given at most a `this` calls as `console.log` does, since Node's
    /// console methods are bound to their console already (`ops::call`).
    LogBind,
    Argv,
    /// An element of `process.argv`: its bytes, or `undefined` past its end.
    Argument,
    /// A string an edge row wrote (a Number's `toFixed` text, ASCII): its bytes' address and length.
    Bytes,
    /// Method `NUMBER_METHODS[i]` of `Number.prototype`, read from a Number, a Static value: its call formats the
    /// receiver through an edge row (`ops::NUMBER_METHODS`).
    NumberMethod(u8),
    /// `charCodeAt` read from a string, a Static method of `String.prototype` (no program writes the intrinsic
    /// prototype): its call of a text the build holds at an index it holds is the code unit, Static (`ops::call`).
    CharCodeAt,
    /// `charAt` read from a text, a Static method of `String.prototype`: its call is the one-unit text there, Static
    /// at an index the build holds, else a string value read off a table of the text's units (`text_units`).
    CharAt,
    /// `String.fromCharCode` (no program writes it): its call of one ASCII unit is that unit's one-unit string, a
    /// record of a table of them (`text_units`).
    FromCharCode,
    /// `substring` or `slice` read from a run-time string: its call between int32 bounds is a string value, the bytes
    /// between them where the string is ASCII (`string_slices`).
    Substring(Cut),
    /// `toString` or `valueOf` read from a run-time string: its call is the string.
    OwnString,
    /// A method the program stored on `String.prototype`, read from a dynamic word that holds a primitive: the method
    /// where the word holds a string, else `undefined`; held as the byte of that test, which only a truthiness branch
    /// reads (`heap::maybe_null_narrowed` narrows the word to its string on the truthy edge).
    StringProbe(u32),
    /// `substr` read from an edge row's ASCII string: its call from a Static start is the bytes past it (`text_units`).
    Substr,
    /// The object of regular expression literal site `site`, a Static value: its pattern and flags (`regexp`).
    RegExp(u32),
    /// A method that runs a literal's matcher, read from its object or from a string, a Static value (`regexp`).
    Matcher(super::regexp::Method),
    /// What `exec` answers where nothing reads it: its call runs for what it does, and holds no word (`regexp`).
    Found,
    /// A string built of texts and values captured where it was built.
    Concat(Held<[Piece]>),
    Null,
    /// An error a `new Error(message)` (or `TypeError`, `RangeError`) built, or the TypeError a null object's field
    /// read raises: a pointer to its record, its class word and its message's bytes and length (`unwind::ERROR_WORDS`).
    Failure,
    /// An object its class's constructor (a function index) built: a pointer to its fields.
    Object(u32),
    /// An object of the class, or `null`: a pointer that may be null.
    Ref(u32),
    /// An object of the class (none before a round finds one), `null` or `undefined` (a hole of `new Array(n)`, a
    /// missing return): a pointer that is 0 for either. Only what treats `null` and `undefined` alike reads it: a
    /// field (whose fault is the same TypeError), truthiness, a loose test against `null`, a copy; a strict
    /// comparison, `typeof` or a print declines.
    Nullish(Option<u32>),
    /// An int32 in this range, or `undefined` (a hole of `new Array(n)` an int store fills), or also `null` where the
    /// flag says so: a binary64, NaN for `undefined` and `null` (no NaN is an int32, so NaN names them and only them).
    /// An operator that reads `undefined` as NaN (an arithmetic or relational one, `ops::numeric`) reads it as the
    /// Number it holds where it cannot be `null`, and a relation that holds proves it the int32
    /// (`ops::bounded`); any operator that tells `undefined` from `null` or from NaN (an equality, `typeof`, a
    /// print, `+`) declines.
    Optional(IntRange, bool),
    /// A binary64 Number, or `undefined` (a hole, NaN as `Optional`'s is), also `null` where the flag says so: what a
    /// growing array's elements join where a Number is stored past its holes. Operators read it as `Optional` does
    /// (`ops::numeric`); any that tells `undefined` from NaN or from `null` declines, as for `Optional`.
    NumberOptional(bool),
    /// A class's prototype (`C.prototype`), known whole: what its fields hold are the class's
    /// methods, Static facts of the closed program (`heap::Facts::methods`).
    Prototype(u32),
    /// A boolean, a comparison's result: a byte, 0 or 1.
    Boolean,
    /// An array literal built at (function, pc): a pointer to its fixed count of words
    /// (`heap::Facts::arrays`).
    Array(u32, u32),
    /// Growing arrays of two or more sites (sorted) that reach one place: a pointer to one of their records. Their
    /// records share one layout (`heap::GROWN_WORDS`), and their values are one join, which `union::link_arrays` keeps
    /// the same at every member, so an element read or store through the union is one place of one representation.
    Arrays(Held<[(u32, u32)]>),
    /// The int32 residue (modulo 2^32) of an integer in this range (within `IntRange::EXACT`, so its
    /// binary64 is exact): an integer operation whose every use applies ToInt32 (`aot_facts::truncated`),
    /// computed wrapping. No other instruction reads it.
    Wrapped(IntRange),
    /// An object of one of two or more classes (sorted): a pointer whose object's first word is its class
    /// (`union::tagged`). Where the flag says so it may also be `null` or `undefined`, the words 0 and
    /// `register_emit::UNDEFINED_WORD` on the first page: only what reads them alike reads it (a field or a method,
    /// whose fault is the TypeError; truthiness; a loose test against `null`; a copy), as for `Nullish`.
    Union(Held<[u32]>, bool),
    /// Method `atom` read from a `Union`: the closure is the receiver's class's, which the call
    /// picks by the class word (`union::targets`).
    Method(u32),
    /// `call` of `Function.prototype` read from closure `f`, a Static method no program writes: its call is `f`'s,
    /// with its first argument as `this` (`ops::call`).
    Invoke(u32),
    /// `apply` of `Function.prototype` read from closure `f`: a forwarding call (`f.apply(t, arguments)`) is `f`'s,
    /// with `t` as `this` and the caller's arguments as its own (`ops::forwarding_call`).
    Apply(u32),
    /// The length of an array of the literal at `Bound::site` when it was read, from the frame slot `Bound::holder`:
    /// an int32 at least 0. Arrays only grow (a residual array is never shortened), so an index below it stays below
    /// that array's length.
    Length(Bound),
    /// An int32 in this range, at least 0 and below a `Length` of the array `Bound` names: an index the build proved
    /// in bounds at the comparison that bounded it (`ops::bounded`), so a read of that array at it needs no test.
    Below(Bound, IntRange),
    /// `push` of the array literal at (function, pc), a Static method: its call appends to the array, whose words
    /// then grow (`heap::Facts::grown`).
    Push((u32, u32)),
    /// `pop` of the array literal at (function, pc), a Static method: its call removes the array's last value and
    /// answers it, or `undefined` where it holds none (`heap::Facts::popped`).
    Pop((u32, u32)),
    /// `join` of the array literal at (function, pc), a Static method: its call writes the array's strings, the
    /// separator between them, as one string (`Emitter::join`).
    Join((u32, u32)),
    /// A closure of function `f` whose maker keeps its environment in a record (`heap::Facts::bound`): a pointer
    /// to that record, which its calls pass and its captures read through.
    Bound(u32),
    /// One of two or more closures (sorted functions), or of one closure or `null` where the flag says it may be
    /// `null`: a word holding the closure's record address (0 for one with none) tagged in its low bits with the
    /// function's tag (`Analysis::closure_tag`), or 0 for `null`. A call picks its function by the tag.
    Closures(Held<[u32]>, bool),
    /// A boolean the build knows: a test its operand's kind decides (`typeof` of a value the build holds whole).
    Bool(bool),
    /// A string the build does not hold whole (paths that disagree on which text it is): a pointer to its length word,
    /// then its bytes (`closed_code::string_bytes`). A text the build holds conforms to it as its constant in the
    /// image's data; a value it builds, as the text the support object's text rows write (`Edge::TextString`).
    Str,
    /// A string value (`Str`), `null` or `undefined` (a variable a path has not assigned yet, a return of `null`): its
    /// pointer, `null`'s 0 or `undefined`'s word (`register_emit::UNDEFINED_WORD`), both below every string's. Only
    /// what tells an absent value from a string reads it: a loose test against `null`, which narrows it to the string
    /// (`heap::null_narrowed`), an equality with a string that is never absent (`ops::string_equality`), a copy.
    NullishStr,
    /// A Number a non-writable, non-configurable global names (`ops::FROZEN_NUMBERS`): `Infinity`, `NaN`.
    Frozen(u8),
    /// Export `stdin_lines::EXPORTS[i]` of a built-in module, which an import binding names.
    Export(u8),
    /// `process.stdin`.
    Stdin,
    /// The readline interface `createInterface` made over standard input (`stdin_lines`), its async iterator, and
    /// that iterator's `next`: Static values of the closed program.
    Lines,
    LineIterator,
    LineNext,
    /// What a call of `next` answers (the promise of the next line), what awaiting that answers (the iterator
    /// result), and that result's `value` (the line): each the line's UTF-16 units' address, null past the last
    /// line, and their count. All three borrow the input until the next call of `next` (`stdin_lines::stepped`).
    LinePromise,
    LineStep,
    Line,
    /// A value paths disagree on the kind of, each of which boxes (`dynamic`): one word that says what it holds, its
    /// objects of these classes (sorted), each of which carries its class word (`union::tagged`), its arrays literals
    /// of these sites (sorted).
    Dynamic(Held<[u32]>, Held<[(u32, u32)]>),
    /// Paths disagree on what it is: reading it ends the residual program.
    Top,
}

/// The intrinsic constructors the residual builds with: `new Date()` a time value, `new Array()` and `new Object()`
/// an empty array or object of the construction's site, as the literals `[]` and `{}` are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intrinsic {
    Date,
    Array,
    Object,
    /// `Error`, `TypeError` and `RangeError`: an error record of the class `unwind::ERROR_NAMES` names.
    Error,
    TypeError,
    RangeError,
    /// `String(value)`: the value's text, as a concatenation holds its part (`ops::call`).
    String,
}

/// A part of a `Concat`: a text, or the value operand `side` of the `+` at `pc` held there.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Piece {
    Text(Rc<str>),
    Value { pc: u32, side: u8, kind: Val },
}

/// The rank of an int32 kind: the narrowest numeric kind.
pub(super) const RANK_INT32: u8 = 0;
/// Any int32.
pub(super) const INT32: Val = Val::Int(IntRange::FULL);
/// The rank of an int32-or-absent kind (`Val::Optional`): a word holding the int32 sign-extended, or
/// `closed_code::ABSENT_INT32` for `undefined` and `null`.
pub(super) const RANK_OPTIONAL: u8 = 1;
/// The rank of a Number kind: the widest numeric kind, a binary64.
pub(super) const RANK_NUMBER: u8 = 2;
/// The rank a comparison of addresses compares at: past every numeric kind.
pub(super) const RANK_POINTER: u8 = 3;

/// The join of two int32-ranked kinds: a residue where either is one (at least every int32), else an
/// int32 of the widened range (`widened`).
fn integers(left: &Val, right: &Val, widen: Widen) -> Val {
    let (Some(a), Some(b)) = (left.range(), right.range()) else {
        return INT32;
    };
    match (left, right) {
        (Val::Wrapped(_), _) | (_, Val::Wrapped(_)) => {
            Val::Wrapped(widen(a, b).join(IntRange::FULL))
        }
        _ => Val::Int(
            widen(a, b)
                .intersect(IntRange::FULL)
                .unwrap_or(IntRange::FULL),
        ),
    }
}

/// How a join meets two ranges: widened (`widened`) or their hull (`IntRange::join`).
type Widen = fn(IntRange, IntRange) -> IntRange;

/// The join of `a`, what a point held, and `b`, what reaches it now: `a` where it holds `b`, else their hull with each
/// bound that grew moved out to the nearest program constant past it, or else to an end of a two's complement width of
/// twice its bits (`-2^bits` below, `2^bits - 1` above; 0 where the bound stays on its side of 0; within int32 where it
/// was), so a chain of joins (a loop's, or a counter field's across rounds) ends within the constants plus five steps.
/// A comparison narrows a widened index again where it is tested (`ops::bounded`), and a forward join keeps that
/// (`Val::hull`).
fn widened(a: IntRange, b: IntRange) -> IntRange {
    widened_in(a, b, WIDENING.with(std::cell::Cell::get))
}

/// `widened` at a loop's head (a back edge's join, `propagate`): a counter's climb there stops only at the constants
/// the program compares with, where its test narrows it again (`ops::bounded`), not at every constant on its way, each
/// of which cost the solve another walk of the loop's body (raytrace's compile: 1.60G Ir to 1.16G).
fn head_widened(a: IntRange, b: IntRange) -> IntRange {
    widened_in(a, b, WIDENING.with(std::cell::Cell::get).max(Widening::Compared))
}

/// `widened` at the thresholds of widening stage `stage`.
fn widened_in(a: IntRange, b: IntRange, stage: Widening) -> IntRange {
    if a.contains(b) {
        return a;
    }
    super::reuse::note(|reads| reads.widened = true);
    let hull = a.join(b);
    // A bound that grew stops first at the nearest int32 constant of the program past it (widening with
    // thresholds): a join of the constants a program passes (ids, sizes) keeps their hull, which an index into a
    // literal of that size needs, and a chain of joins still ends, the thresholds being finite.
    let (low, high) = THRESHOLDS.with(|thresholds| {
        let thresholds = thresholds.borrow();
        let thresholds = &thresholds[stage as usize];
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
    });
    // The power of two past the magnitude `bound` at twice its bit length, saturating: a chain of joins doubles the
    // bits a round, so it reaches int32's end within five rounds where the bits a round would take thirty-one.
    let width = |bound: i64| {
        1_i64
            .checked_shl(2 * (u64::BITS - bound.unsigned_abs().leading_zeros()))
            .filter(|power| *power > 0)
            .unwrap_or(i64::MAX)
    };
    IntRange {
        min: match hull.min {
            min if min == a.min => min,
            min if min >= 0 => low.unwrap_or(0),
            min => (min + 1)
                .checked_neg()
                .map_or(i64::MIN, |magnitude| -width(magnitude))
                .max(if min >= IntRange::FULL.min {
                    IntRange::FULL.min
                } else {
                    i64::MIN
                }),
        },
        max: match hull.max {
            max if max == a.max => max,
            max if max <= 0 => 0,
            max => high
                .filter(|t| *t < width(max).saturating_sub(1))
                .unwrap_or_else(|| width(max).saturating_sub(1))
                .min(if max <= IntRange::FULL.max {
                    IntRange::FULL.max
                } else {
                    i64::MAX
                }),
        },
    }
}

/// The join of two strings built of the same pieces: each value piece of the join of its kinds
/// (one `+` operand reached with a constant's kind on one path and a wider one on another).
fn concat(a: &[Piece], b: &[Piece]) -> Val {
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
                kind: x.join(y),
            })
            .filter(|piece| !matches!(piece, Piece::Value { kind: Val::Top, .. })),
            _ => None,
        })
        .collect();
    joined.map_or(Val::Top, |pieces| Val::Concat(pieces.into()))
}

impl Val {
    /// Whether an object kind holds `undefined` apart from `null`, as its own word (`register_emit::UNDEFINED_WORD`):
    /// a maybe-null object or a union that joins `undefined`.
    pub(super) fn holds_undefined(&self) -> bool {
        matches!(
            self,
            Val::Nullish(_) | Val::Union(_, true) | Val::NullishStr
        )
    }

    /// The numeric kinds, in widening order.
    pub(super) fn rank(&self) -> Option<u8> {
        match self {
            Self::Int(_) | Self::Wrapped(_) | Self::Length(_) | Self::Below(..) => Some(RANK_INT32),
            Self::Number | Self::Real(..) | Self::Integer(_) => Some(RANK_NUMBER),
            _ => None,
        }
    }

    /// The integers a kind holds as a value: an int32's range or an `Integer`'s (`None` for a kind that is no integer
    /// value; a `Wrapped` residue is not one).
    pub(super) fn integer(&self) -> Option<IntRange> {
        match self {
            Self::Integer(range) => Some(*range),
            Self::Int(_) | Self::Below(..) | Self::Length(_) => self.range(),
            _ => None,
        }
    }

    /// A Number known to lie in `low..=high` (`Val::Real`), with `-0` among its members where `negative_zero` says;
    /// the caller orders the bounds (`total_min`, `total_max`).
    pub(super) fn real(low: f64, high: f64, negative_zero: bool) -> Self {
        Self::Real(low, high, negative_zero, false)
    }

    /// The kind a word that crosses a function or a field holds a value of this kind as: a concatenation as the string
    /// value it makes (`Emitter::conform`), whose pieces are captures of one function's frame; any other kind as itself.
    pub(super) fn as_word(&self) -> Val {
        match self {
            Self::Concat(_) => Self::Str,
            kind => kind.clone(),
        }
    }

    /// Whether it is a Number or `undefined` (an `Optional` or a `NumberOptional`, which a growing array's holes join):
    /// what an element of an array may hold, numeric as `rank` reads it.
    pub(super) fn numeric_or_undefined(&self) -> bool {
        self.rank().is_some() || self.may_be_absent()
    }

    /// Whether a numeric kind may hold `undefined` or `null` (`Optional`, `NumberOptional`).
    pub(super) fn may_be_absent(&self) -> bool {
        matches!(self, Self::Optional(..) | Self::NumberOptional(_))
    }

    /// The rank of the word a value of this kind is held in: a numeric kind's own, and a Date's time value's (a
    /// binary64). Where the value's JS type matters (an operator, a join, a string piece) `rank` is the one read.
    pub(super) fn held_rank(&self) -> Option<u8> {
        match self {
            Self::Optional(..) => Some(RANK_OPTIONAL),
            Self::Date | Self::NumberOptional(_) => Some(RANK_NUMBER),
            kind => kind.rank(),
        }
    }

    /// Whether the image holds it as a string's bytes and length (`Held::Bytes`): an argument, or an edge row's text.
    pub(super) fn held_bytes(&self) -> bool {
        matches!(self, Self::Argument | Self::Bytes)
    }

    /// Whether the image holds it in two words (`Held::Bytes`): a string's bytes and length, or a line's units and
    /// count (`Val::Line`).
    pub(super) fn held_pair(&self) -> bool {
        self.held_bytes() || matches!(self, Self::LinePromise | Self::LineStep | Self::Line)
    }

    /// Whether it borrows the input's current line (`stdin_lines::stepped`).
    pub(super) fn borrowed(&self) -> bool {
        match self {
            Self::LinePromise | Self::LineStep | Self::Line => true,
            Self::Length(bound) | Self::Below(bound, _) => {
                bound.site == super::stdin_lines::LINE_SITE
            }
            _ => false,
        }
    }

    pub(super) fn of_rank(rank: u8) -> Self {
        if rank == RANK_INT32 {
            INT32
        } else {
            Self::Number
        }
    }

    /// Whether it is a string that is never `undefined` (an argument may be): one a join with another holds as its
    /// pointer (`Str`).
    pub(super) fn string(&self) -> bool {
        matches!(
            self,
            Self::Text(_) | Self::Concat(_) | Self::Bytes | Self::Str
        )
    }

    /// Whether the code holds it as a pointer: an object, or `null`.
    pub(super) fn is_pointer(&self) -> bool {
        matches!(
            self,
            Self::Null
                | Self::Object(_)
                | Self::Ref(_)
                | Self::Nullish(_)
                | Self::Array(..)
                | Self::Arrays(_)
                | Self::Union(..)
                | Self::Bound(_)
                | Self::Closures(..)
                | Self::Failure
                | Self::Str
                | Self::NullishStr
                | Self::Dynamic(..)
        )
    }

    /// Whether it is a method of a host prototype or namespace the build holds whole (`Math.floor`, a Number's
    /// `toFixed`, a string's `charAt`): a function no program writes.
    pub(super) fn host_method(&self) -> bool {
        matches!(
            self,
            Self::MathFunction(_)
                | Self::Builtin(_)
                | Self::NumberMethod(_)
                | Self::CharCodeAt
                | Self::CharAt
                | Self::Substring(_)
                | Self::OwnString
                | Self::FromCharCode
                | Self::Substr
        )
    }

    /// Whether it is a dynamic word that holds no object and no array: a primitive, `null` or `undefined`.
    pub(super) fn primitive_word(&self) -> bool {
        matches!(self, Self::Dynamic(classes, sites) if classes.get().is_empty() && sites.get().is_empty())
    }

    /// Whether it is an array: an array literal's, or one of several sites'.
    pub(super) fn is_array(&self) -> bool {
        matches!(self, Self::Array(..) | Self::Arrays(_))
    }

    /// Whether it is a run-time string value, which may be absent (`NullishStr`): a pointer to its length word.
    pub(super) fn string_value(&self) -> bool {
        matches!(self, Self::Str | Self::NullishStr)
    }

    /// Whether it is a string or an absent value with no class: a join of the two is a `NullishStr`.
    fn string_or_absent(&self) -> bool {
        self.string()
            || matches!(
                self,
                Self::Null | Self::Undefined | Self::Nullish(None) | Self::NullishStr
            )
    }

    /// Whether it is one value the build holds whole (a Static fact of the closed program): a word that holds it
    /// stores and reads nothing, so its stores and reads fold.
    pub(super) fn whole(&self) -> bool {
        matches!(
            self,
            Self::Undefined
                | Self::Text(_)
                | Self::Closure(_)
                | Self::Invoke(_)
                | Self::Apply(_)
                | Self::Prototype(_)
                | Self::Process
                | Self::Math
                | Self::Constructor(_)
                | Self::RegExp(_)
                | Self::Matcher(_)
                | Self::Console
                | Self::Log
                | Self::LogBind
                | Self::Argv
                | Self::Push(_)
                | Self::Pop(_)
                | Self::Join(_)
                | Self::Bool(_)
                | Self::Frozen(_)
                | Self::Export(_)
                | Self::Stdin
                | Self::Lines
                | Self::LineIterator
                | Self::LineNext
        ) || self.host_method()
    }

    /// Its truthiness, where the kind decides it: `undefined` and `null` are falsy; a closure, an object and a host
    /// object truthy; a text by its length; an int32 by whether its range holds 0.
    pub(super) fn truth(&self) -> Option<bool> {
        match self {
            Self::Undefined | Self::Null => Some(false),
            Self::Bool(value) => Some(*value),
            Self::Closure(_)
            | Self::Invoke(_)
            | Self::Apply(_)
            | Self::Bound(_)
            | Self::Object(_)
            | Self::Union(_, false)
            | Self::Prototype(_)
            | Self::Array(..)
            | Self::Process
            | Self::Math
            | Self::Constructor(_)
            | Self::RegExp(_)
            | Self::Matcher(_)
            | Self::Date
            | Self::Failure
            | Self::Console
            | Self::Log
            | Self::LogBind
            | Self::Argv
            | Self::Closures(_, false) => Some(true),
            kind if kind.host_method() => Some(true),
            Self::Text(text) => Some(!text.get().is_empty()),
            Self::Int(range) if range.min == 0 && range.max == 0 => Some(false),
            Self::Int(range) if range.min > 0 || range.max < 0 => Some(true),
            // A binary64 range: falsy where it holds only zeros (either sign) and NaN, truthy where it excludes zero
            // and NaN.
            Self::Real(low, high, _, _) if *low == 0.0 && *high == 0.0 => Some(false),
            Self::Real(low, high, _, false) if *low > 0.0 || *high < 0.0 => Some(true),
            _ => None,
        }
    }

    /// Whether it is `null`, `undefined`, or an object of one class that may be either (`Nullish`).
    fn nullish(&self) -> bool {
        matches!(self, Self::Null | Self::Undefined | Self::Nullish(_)) || self.class().is_some()
    }

    /// Whether it may be `undefined` among objects (`Nullish`).
    fn undefined(&self) -> bool {
        matches!(self, Self::Undefined | Self::Nullish(_))
    }

    /// The class of an object kind.
    pub(super) fn class(&self) -> Option<u32> {
        match self {
            Self::Object(class) | Self::Ref(class) | Self::Nullish(Some(class)) => Some(*class),
            _ => None,
        }
    }

    /// The integers an integer kind may be.
    pub(super) fn range(&self) -> Option<IntRange> {
        match self {
            Self::Int(range) | Self::Wrapped(range) | Self::Below(_, range) => Some(*range),
            Self::Length(_) => IntRange::bounds(0, IntRange::FULL.max),
            _ => None,
        }
    }

    /// The classes a non-null object kind may be of.
    /// The sites of the growing or literal arrays a kind may be.
    pub(super) fn array_sites(&self) -> Option<Vec<(u32, u32)>> {
        match self {
            Self::Array(function, pc) => Some(vec![(*function, *pc)]),
            Self::Arrays(sites) => Some(sites.get().to_vec()),
            _ => None,
        }
    }

    pub(super) fn objects(&self) -> Option<Ids> {
        match self {
            Self::Object(class) => Some(Ids::One([*class])),
            Self::Union(classes, false) => Some(Ids::Held(classes.get())),
            _ => None,
        }
    }

    /// The classes an object kind may be of, and whether it may also be `null` or `undefined`: `null`, `undefined`
    /// and a maybe-absent object's absence are of none.
    pub(super) fn nullable_objects(&self) -> Option<(Ids, bool)> {
        match self {
            Self::Object(class) => Some((Ids::One([*class]), false)),
            Self::Ref(class) | Self::Nullish(Some(class)) => Some((Ids::One([*class]), true)),
            Self::Union(classes, nullable) => Some((Ids::Held(classes.get()), *nullable)),
            Self::Null | Self::Undefined | Self::Nullish(None) => Some((Ids::Empty, true)),
            _ => None,
        }
    }

    /// The functions a closure kind may be, and whether it may be absent: `null` or `undefined` itself is none, and
    /// is absent (a closure set's word 0 holds either, as `nullable_objects` reads both alike).
    pub(super) fn closures(&self) -> Option<(Ids, bool)> {
        match self {
            Self::Closure(function) | Self::Bound(function) => Some((Ids::One([*function]), false)),
            Self::Closures(functions, absent) => Some((Ids::Held(functions.get()), *absent)),
            Self::Null | Self::Undefined | Self::Nullish(None) => Some((Ids::Empty, true)),
            _ => None,
        }
    }

    pub(super) fn join(&self, other: &Self) -> Self {
        self.merged(other, widened)
    }

    /// `join` at a loop's head (`head_widened`).
    pub(super) fn head_join(&self, other: &Self) -> Self {
        self.merged(other, head_widened)
    }

    /// The join of `self` and `other` with no bound rounded out (`IntRange::join`): where control arrives other than by
    /// a back edge, which `join` widens, so a range a comparison narrowed stays narrowed past the branch.
    pub(super) fn hull(&self, other: &Self) -> Self {
        self.merged(other, IntRange::join)
    }

    fn merged(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
            (Self::Unset, value) | (value, Self::Unset) => value.clone(),
            (left, right) if left == right => left.clone(),
            (left, right) if let Some(joined) = super::dynamic::into_word(left, right) => joined,
            // Two int32 ranges meet no arm before their ranks' (`integers`).
            (Self::Int(_), Self::Int(_)) => integers(self, other, widen),
            (left, right) if let Some(joined) = optional(left, right, widen) => joined,
            (left, right) if let Some(joined) = number_optional(left, right) => joined,
            // `undefined` joined into `null` or an object kind is a word 0 too, read only where it reads as `null` does.
            (left, right)
                if left.nullish() && right.nullish() && (left.undefined() || right.undefined()) =>
            {
                match (left.class(), right.class()) {
                    (Some(a), Some(b)) if a != b => super::union::nullable(&[a], &[b], true),
                    (a, b) => Self::Nullish(a.or(b)),
                }
            }
            (Self::Null, object) | (object, Self::Null) if object.class().is_some() => {
                Self::Ref(object.class().unwrap_or_default())
            }
            (left, right) if left.class().is_some() && left.class() == right.class() => {
                Self::Ref(left.class().unwrap_or_default())
            }
            // A closure a later round finds keeps a record (`heap::Facts::records`) is that record's: a round
            // before the boxing was proven saw it bare, so the bound form is the one above it.
            (Self::Closure(a), Self::Bound(b)) | (Self::Bound(b), Self::Closure(a)) if a == b => {
                Self::Bound(*a)
            }
            // A method read of one class's object a round before its receiver joined into a union read the class's
            // closure: the union's method (`Val::Method`) is above it, the closure the receiver's class picks.
            // An `undefined` (or a maybe-`undefined` object) joins no method read: its call would not test the absence.
            (Self::Method(atom), other) | (other, Self::Method(atom))
                if other.closures().is_some()
                    && !matches!(other, Self::Undefined | Self::Nullish(None)) =>
            {
                Self::Method(*atom)
            }
            (left, right) if left.closures().is_some() && right.closures().is_some() => {
                closures(left, right)
            }
            (left, right) if left.array_sites().is_some() && right.array_sites().is_some() => {
                let mut sites = left.array_sites().unwrap_or_default();
                sites.extend(right.array_sites().unwrap_or_default());
                sites.sort_unstable();
                sites.dedup();
                match sites.as_slice() {
                    [site] => Self::Array(site.0, site.1),
                    _ => Self::Arrays(sites.into()),
                }
            }
            // Concatenations of one shape stay one, their captures joined; strings that differ otherwise, or one the
            // build does not hold whole, are one word, its pointer.
            (left, right) if left.string() && right.string() => match (left, right) {
                (Self::Concat(a), Self::Concat(b)) if a.get().len() == b.get().len() => {
                    match concat(&a.get(), &b.get()) {
                        Self::Top => Self::Str,
                        joined => joined,
                    }
                }
                _ => Self::Str,
            },
            // A string on some paths and `null` or `undefined` on others (two absent values met an arm above).
            (left, right) if left.string_or_absent() && right.string_or_absent() => {
                Self::NullishStr
            }
            // Booleans the build knows on different paths, or one it does not: a byte, 0 or 1.
            (Self::Bool(_) | Self::Boolean, Self::Bool(_) | Self::Boolean) => Self::Boolean,
            // Two indices below one array's length stay below it: below a length, which is at most int32's largest.
            (Self::Below(bound, a), Self::Below(other, b)) if bound == other => {
                let indices = IntRange::bounds(0, IntRange::FULL.max - 1).unwrap_or(IntRange::FULL);
                Self::Below(*bound, widen(*a, *b).intersect(indices).unwrap_or(indices))
            }
            (left, right)
                if left.rank() == Some(RANK_INT32) && right.rank() == Some(RANK_INT32) =>
            {
                integers(left, right, widen)
            }
            (left, right) if let Some(joined) = integer_hull(left, right, widen) => joined,
            // Intervals join as their hull: a Number bounded by both (an int32 bounds as its own value).
            (left, right) if let Some(joined) = super::reals::hull(left, right) => joined,
            (left, right) => match (left.objects(), right.objects(), left.rank(), right.rank()) {
                (Some(a), Some(b), ..) => super::union::union(&a, &b),
                (_, _, Some(a), Some(b)) => Self::of_rank(a.max(b)),
                // Objects of classes that differ, where either may be absent: a union that may be `null` or `undefined`.
                _ => match (left.nullable_objects(), right.nullable_objects()) {
                    (Some((a, x)), Some((b, y))) if !a.is_empty() || !b.is_empty() => {
                        super::union::nullable(&a, &b, x || y)
                    }
                    _ => super::dynamic::joined(left, right).unwrap_or(Self::Top),
                },
            },
        }
    }
}

/// The join of two integer values one of which is an `Integer`: their hull, widened as the int32 joins are and then to
/// every integral binary64 (`integral::widened`), which bounds the chain of joins. `None` unless both are integers and
/// one is an `Integer`.
fn integer_hull(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
    let integral = matches!(left, Val::Integer(_)) || matches!(right, Val::Integer(_));
    let (a, b) = (left.integer()?, right.integer()?);
    if !integral {
        return None;
    }
    Some(Val::Integer(super::integral::widened(widen(a, b), a, b)))
}

/// The lesser of two binary64s in the total order, where `-0` is below `+0` (`f64::min` leaves the zeros' order open).
pub(super) fn total_min(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_gt() {
        b
    } else {
        a
    }
}

/// The greater of two binary64s in the total order (`total_min`).
pub(super) fn total_max(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_lt() {
        b
    } else {
        a
    }
}

/// The join of an int32 kind and `undefined` or `null` (or an `Optional`): an `Optional` of the widened range,
/// `null` among its values where either may be `null`; `None` where neither side may be absent or one is no int32.
fn optional(left: &Val, right: &Val, widen: Widen) -> Option<Val> {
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
        (Some(a), Some(b)) => widen(a, b).intersect(IntRange::FULL)?,
        (Some(range), None) | (None, Some(range)) => range,
        (None, None) => return None,
    };
    Some(Val::Optional(range, a_null || b_null))
}

/// The join of a binary64 Number (or an int32 kind) and `undefined` or `null`, one of which is absent where the other is a
/// Number: a `NumberOptional`, `null` among its values where either may be. `None` where neither side may be absent,
/// or both are int32s (`optional`'s).
fn number_optional(left: &Val, right: &Val) -> Option<Val> {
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
        .then(|| Val::NumberOptional(a_null || b_null))
}

/// The most functions a closure set holds: its word's tag bits' (`closed_code::CLOSURE_TAG_MASK`), 0 for none.
const MOST_CLOSURES: usize = TAG_LIMIT as usize;

/// The join of two closure kinds of which neither is the other's: the set of both's functions, maybe `null` where
/// either may be; `Top` past `MOST_CLOSURES`.
fn closures(left: &Val, right: &Val) -> Val {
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

/// The kinds of one function: its parameters', what it returns, and every register's (then
/// every environment local's) before each instruction, `None` where control never reaches.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FunctionKinds {
    pub(super) params: Vec<Val>,
    /// Its `this`: the object a construction of it builds, else `undefined`.
    pub(super) this: Val,
    /// The argument count its calls pass (`enter`): a function reading `arguments` takes a copy per count (`group_by_count`).
    pub(super) argc: Argc,
    /// Whether a call enters it other than as a construction, so its `this` may be an object made before the call.
    pub(super) plain: bool,
    pub(super) returns: Val,
    /// What a throw that leaves it may throw: the errors it, or a function it calls, raises and no handler of its
    /// own catches (`Val::Failure`), else `Unset`.
    pub(super) throws: Val,
    pub(super) states: super::states::States,
    /// The relations between int registers that hold at each pc, beside its `states` (`trails::LeTable`).
    pub(super) relations: Vec<LeTable>,
    /// Whether the objects it allocates die when it returns (`heap::owns_region`).
    pub(super) region: bool,
    /// Each loop's element-access summary, by head pc (`loop_access`).
    pub(super) loops: super::loop_access::Table,
    /// Why an instruction it reaches has no residual, each naming its pc: nothing runs past a refused instruction, and
    /// the program is refused with every function's refusals at once (`refused`).
    pub(super) refusals: Vec<String>,
    /// The array unions (`union::array_union`) its `states` hold, in their order: what each round's `union::link_arrays`
    /// reads of them, taken once per solve, so a function the round reuses is not walked again.
    pub(super) state_unions: Vec<Rc<[(u32, u32)]>>,
}

/// The argument count a function's calls pass: none yet, one count, or several (its `arguments.length` is then not
/// a constant of the function, and it takes a copy per count, `group_by_count`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Argc {
    Unset,
    Count(usize),
    Varies,
}

impl Argc {
    /// The count once a call passes `count` arguments: the first call's, and `Varies` once two calls differ.
    fn with(self, count: usize) -> Self {
        match self {
            Self::Unset => Self::Count(count),
            Self::Count(known) if known == count => self,
            _ => Self::Varies,
        }
    }
}

impl FunctionKinds {
    /// The count `f.apply(t, arguments)` forwards to `callee`: the calls' one count, or where they pass several, the
    /// parameters' (the most any call passes, a shorter call's missing ones `undefined`), which a callee that reads no
    /// `arguments` cannot tell from each call's own. `None` where neither holds.
    pub(super) fn forwarded_count(
        &self,
        bodies: &super::bodies::Bodies,
        callee: u32,
    ) -> Option<usize> {
        match self.argc {
            Argc::Count(count) => Some(count),
            Argc::Varies if !bodies.reads_arguments(callee) => Some(self.params.len()),
            Argc::Varies | Argc::Unset => None,
        }
    }

    fn called(params: Vec<Val>, this: Val) -> Self {
        Self {
            params,
            this,
            argc: Argc::Unset,
            plain: false,
            returns: Val::Unset,
            throws: Val::Unset,
            states: super::states::States::default(),
            relations: Vec::new(),
            region: false,
            loops: Vec::new(),
            refusals: Vec::new(),
            state_unions: Vec::new(),
        }
    }
}

/// A call the analysis saw: the callee, its arguments and its `this`, and the site (caller, pc) of a plain call of
/// one closure, which a copy of the callee could take (`bodies::Specialized`).
pub(super) type Call = (u32, Vec<Val>, Val, Option<(u32, u32)>);

/// What a round of the analysis gathers beside each function's kinds: its calls, and the facts
/// it joins into the heap's (`heap::Facts`).
pub(super) struct Out {
    pub(super) calls: Vec<Call>,
    pub(super) facts: super::heap::Facts,
}

/// The kinds of the functions a residual program reaches from its entry, the module body
/// the program's function 0 wraps (`entry`), which the image's `main` runs.
pub(super) struct Analysis {
    pub(super) entry: u32,
    /// Each function's instructions, with the calls of small leaf closures unfolded (`bodies`).
    pub(super) bodies: super::bodies::Bodies,
    pub(super) functions: Vec<Option<FunctionKinds>>,
    pub(super) facts: super::heap::Facts,
    /// The classes whose objects carry their class word (`union::tagged`).
    pub(super) tagged: Vec<u32>,
    /// The tag of each function any closure set holds (`Val::Closures`), by function (`closure_tags`): one tag per
    /// function across every set, so a set's word is the same word in every set that holds it.
    pub(super) closure_tags: Vec<(u32, u32)>,
    /// Whether a lowering found a union whose classes keep a field at different places (`field_place`): the fact on
    /// which `lowered` analyzes the program again with its layouts aligned.
    pub(super) split_fields: std::cell::Cell<bool>,
}

impl Analysis {
    /// The tag of `function` in a closure set's word (`Val::Closures`).
    pub(super) fn closure_tag(&self, function: u32) -> Result<i64, String> {
        self.closure_tags
            .binary_search_by_key(&function, |(member, _)| *member)
            .map(|at| i64::from(self.closure_tags[at].1))
            .map_err(|_| format!("function {function} in no closure set"))
    }

    /// Whether a set of `functions` holds each member's word whole: a member's tag past the record's tag bits, so the
    /// set's word is the tag, not a record with the tag in its bits (`closure_tags`).
    pub(super) fn whole_words(&self, functions: &[u32]) -> Result<bool, String> {
        let mut whole = false;
        for function in functions {
            whole |= self.closure_tag(*function)? > TAG_LIMIT;
        }
        Ok(whole)
    }
}

/// Whether `instruction` may raise in the kinds `state`: a named field read or write of an object that may be
/// `null`, whose fault is the TypeError (`heap::NULL_FAULT_BYTES`).
fn raising(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    faulting_object(cx, state, instruction).is_some()
}

/// The object a field read or write of `instruction` faults on where it may be null: its frame slot (`None` for
/// `this`) and kind.
pub(super) fn faulting_object(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Option<(Option<usize>, Val)> {
    let maybe_null = |kind: &Val| {
        matches!(
            kind,
            Val::Ref(_)
                | Val::Nullish(_)
                | Val::Null
                | Val::Closures(_, true)
                | Val::Union(_, true)
        )
    };
    let op = instruction.op();
    let slot = if op.immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup {
        let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
            instruction.field_lookup()
        else {
            return None;
        };
        match (base.register_index(), base.local_index()) {
            (Some(register), _) => Some(usize::from(register)),
            (None, Some(slot)) => Some(cx.registers + usize::from(slot)),
            (None, None) => None,
        }
    } else if op.traits().has(Traits::OWN_FIELD_WRITE) {
        super::heap::written_object(instruction).map(usize::from)
    } else {
        return None;
    };
    let kind = match slot {
        Some(slot) => state.get(slot)?,
        None => cx.this,
    };
    maybe_null(kind).then(|| (slot, kind.clone()))
}

/// The functions a call or construction at `pc` may run, as the callee register's kind names them (none for a
/// host function, which raises nothing the image admits); `None` where the kinds do not name them.
pub(super) fn called(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> Option<Vec<u32>> {
    if instruction.op().control_flow_layout() != quench_runtime::bytecode::ControlFlowLayout::Call {
        return Some(Vec::new());
    }
    match state.get(usize::from(instruction.register_b()))? {
        Val::Closure(function)
        | Val::Bound(function)
        | Val::Invoke(function)
        | Val::Apply(function) => Some(vec![*function]),
        Val::Closures(functions, _) => Some(functions.get().to_vec()),
        Val::Method(atom) => super::union::targets(cx, state, pc, instruction, *atom)
            .ok()
            .map(|targets| super::union::callees(&targets)),
        Val::Log
        | Val::LogBind
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::Matcher(_)
        | Val::Constructor(_)
        | Val::Export(_)
        | Val::LineNext => Some(Vec::new()),
        kind if kind.host_method() => Some(Vec::new()),
        // A callee no round has solved yet calls nothing so far, as its call answers nothing (`ops::call`).
        Val::Unset => Some(Vec::new()),
        _ => None,
    }
}

/// The highest tag a record's low bits hold (`closed_code::CLOSURE_TAG_MASK`): a bound closure's tag is in them.
const TAG_LIMIT: i64 = quench_layers::engine::closed_code::CLOSURE_TAG_MASK;

/// The members of each closure set `functions`' kinds or the heap's holds, and whether the set may be absent.
fn closure_sets(
    functions: &[Option<FunctionKinds>],
    facts: &super::heap::Facts,
) -> Vec<(Vec<u32>, bool)> {
    let mut sets: Vec<(Vec<u32>, bool)> = Vec::new();
    let mut add = |kind: &Val| {
        if let Val::Closures(members, absent) = kind {
            sets.push((members.get().to_vec(), *absent));
        }
    };
    for known in functions.iter().flatten() {
        known.params.iter().for_each(&mut add);
        add(&known.this);
        add(&known.returns);
        known.states.values().for_each(&mut add);
    }
    facts.each_kind(&mut add);
    sets
}

/// The functions any closure set of `functions`' kinds or the heap's holds, with their tags (`Analysis::closure_tags`).
/// While they fit the tag bits a tag is the function's index plus 1, as it always was (`tag_order`).
fn closure_tags(
    functions: &[Option<FunctionKinds>],
    facts: &super::heap::Facts,
) -> Result<Vec<(u32, u32)>, String> {
    let sets = closure_sets(functions, facts);
    let mut members: Vec<u32> = sets
        .iter()
        .flat_map(|(set, _)| set.iter().copied())
        .collect();
    members.sort_unstable();
    members.dedup();
    // A set that may be absent is never called (a call tests its absence first, `call_closures` reads only present
    // sets), so only the present sets decode tags: a present set narrowed out of it is the one that does.
    let decoded: Vec<Vec<u32>> = sets
        .into_iter()
        .filter(|(_, absent)| !absent)
        .map(|(set, _)| set)
        .collect();
    let order = tag_order(members, &decoded, facts)?;
    let mut tags: Vec<(u32, u32)> = order
        .into_iter()
        .enumerate()
        .map(|(at, function)| (function, at as u32 + 1))
        .collect();
    tags.sort_unstable();
    Ok(tags)
}

/// The functions in tag order (`closure_tags`). Past the tag bits, the functions a bound one shares a present set
/// (`decoded`) with take the first tags, as do the bound ones (a record's bits carry them, and a set decodes its
/// members' tags by those bits); the rest follow, whose words are their tags whole, in sets of no bound one.
fn tag_order(
    members: Vec<u32>,
    decoded: &[Vec<u32>],
    facts: &super::heap::Facts,
) -> Result<Vec<u32>, String> {
    if members.len() as i64 <= TAG_LIMIT {
        return Ok(members);
    }
    let mut near: Vec<u32> = members
        .iter()
        .copied()
        .filter(|function| facts.bound(*function))
        .collect();
    for set in decoded
        .iter()
        .filter(|set| set.iter().any(|f| facts.bound(*f)))
    {
        near.extend(set.iter().copied());
    }
    near.sort_unstable();
    near.dedup();
    if near.len() as i64 > TAG_LIMIT {
        return Err(format!(
            "{} bound closures and their set partners past the tag bits",
            near.len()
        ));
    }
    let far = members.iter().filter(|f| near.binary_search(f).is_err());
    Ok(near.iter().chain(far).copied().collect())
}

/// The most specialized copies of callees (`bodies::Specialized`) a program takes: a program whose classes one maker
/// builds (`Class.create`) takes a copy of the maker per class, and of each per-site callee it passes them to.
pub(super) const MOST_COPIES: usize = 32;

/// The most passes over the program's functions before the analysis gives up.
const MOST_ROUNDS: usize = 64;
/// The first rounds a parameter's kind joins its callers' arguments exactly (`IntRange::join`), so an argument the
/// caller's solution has narrowed keeps that range; past them the join widens (`Val::join`), which ends the rounds.
const EXACT_ARGUMENT_ROUNDS: usize = 4;

std::thread_local! {
    /// The state values `analyze`'s solves may still visit before the compile declines
    /// (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`).
    static WORK_LEFT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    /// The most state values one function's solve may hold, a value per slot per pc
    /// (`tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION`).
    static STATE_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    /// The thresholds a widening bound stops at (`widened`), sorted, by `Widening` stage, set by `analyze` for its
    /// run: every int32 constant of the program, the ones it compares a value with (`compared_constants`), none.
    static THRESHOLDS: std::cell::RefCell<[Vec<i64>; WIDENING_STAGES]> =
        const { std::cell::RefCell::new([Vec::new(), Vec::new(), Vec::new()]) };
    /// The widening stage of the solve under way (`Reach::observe`).
    static WIDENING: std::cell::Cell<Widening> = const { std::cell::Cell::new(Widening::Every) };
    /// The atoms of the names the program reads that no binding of the engine's realm holds (`super::unbound`), set
    /// by `analyze` for its run: a read of one raises its ReferenceError, and `typeof` of one is `"undefined"`.
    static UNBOUND: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether global name `atom` is one no binding of the engine's realm holds (`UNBOUND`).
pub(super) fn unbound(atom: u32) -> bool {
    UNBOUND.with(|cell| cell.borrow().contains(&atom))
}

/// Whether `instruction` reads a name no binding holds outside `typeof`: it raises that name's ReferenceError, and
/// nothing runs past it.
pub(super) fn raises_unbound(instruction: WideInstruction) -> bool {
    // The throwing name reads are the rows that decode under a proof of the name (`is_load_name`).
    quench_runtime::staged::meaning_facts::is_load_name(instruction)
        && unbound(instruction.atom_index())
}

/// The int32 constants `program` compares a value with (an operand of a comparison jump): where a counter's growth
/// stops being proved, so the thresholds a widening bound stops at (`widened`). A constant the program only computes
/// with bounds nothing, and a bound that stopped at it would only cost the solve a round per constant.
fn compared_constants(program: &ResidualProgram) -> Vec<i64> {
    (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().value_step() == Some(ValueStep::CompareJump))
        .flat_map(|instruction| [instruction.operand_b(), instruction.operand_c()])
        .filter(|operand| operand.kind() == Some(OperandKind::Constant))
        .filter_map(
            |operand| match program.constants.get(usize::from(operand.payload())) {
                Some(Constant::Number(number)) if is_int32(*number) => Some(*number as i64),
                _ => None,
            },
        )
        .collect()
}

/// Where a widening bound stops (`widened`), by how many rounds the solve under way has run past the last one that
/// reached a new function (delayed widening with thresholds, then plain widening): at every int32 constant of the
/// program; past `tier_policy::RESIDUAL_THRESHOLD_ROUNDS`, only at the constants it compares with; past
/// `tier_policy::RESIDUAL_WIDTH_ROUNDS`, at no constant, a bound doubling its bits a join. The late stages also widen
/// what a function answers against its last answer (`solve_round`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Widening {
    Every,
    Compared,
    Width,
}

/// The count of `Widening` stages, each with its thresholds.
const WIDENING_STAGES: usize = Widening::Width as usize + 1;

/// Sets `THRESHOLDS` for a run over `program`: its int32 constants, and those it compares with.
fn set_thresholds(program: &ResidualProgram) {
    let all = program
        .constants
        .iter()
        .filter_map(|constant| match constant {
            Constant::Number(number) if is_int32(*number) => Some(*number as i64),
            _ => None,
        });
    let thresholds =
        [all.collect(), compared_constants(program), Vec::new()].map(|mut list: Vec<i64>| {
            list.sort_unstable();
            list.dedup();
            list
        });
    THRESHOLDS.with(|cell| *cell.borrow_mut() = thresholds);
}

/// What runs a residual image.
#[derive(Clone, Copy)]
pub(super) enum Host {
    /// An image of its own (`quench compile`), after which nothing runs; `stdin_alone` is the build-time proof that
    /// standard input is the program's sole pending source (`stdin_lines`).
    Image { stdin_alone: bool },
    /// This process, whose engine runs the program again where a fact the analysis assumed fails its check
    /// (`fallback`).
    Engine,
}

/// The kinds of `program`, or why it is not residual: solved over its own instructions, then again
/// over them with every call of a small leaf closure the first solution names unfolded
/// (`splice::unfolded`), where that solution holds, for the run `host` makes of its image.
pub(super) fn analyze(program: &mut ResidualProgram, host: Host) -> Result<Analysis, String> {
    super::dynamic::admit(false);
    analyze_copies(program, host)
}

/// The kinds of `program`, each call site whose arguments clash with the callee's others given a copy of the callee.
fn analyze_copies(program: &mut ResidualProgram, host: Host) -> Result<Analysis, String> {
    super::stdin_lines::begin(matches!(host, Host::Image { stdin_alone: true }));
    super::heap::begin(matches!(host, Host::Engine));
    set_thresholds(program);
    HOLDERS.with(|holders| holders.borrow_mut().clear());
    let instructions: usize = (0..program.function_count())
        .map(|index| program.function(index).instructions().count())
        .sum();
    fund(instructions);
    STATE_LIMIT.with(|limit| {
        limit.set(
            instructions as u64
                * quench_runtime::vm::tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION,
        )
    });
    UNBOUND.with(|cell| *cell.borrow_mut() = super::unbound_atoms(program));
    // A call site whose arguments clash with the callee's other calls gets a copy of the callee, and the program is
    // solved again: each round adds copies, so it ends within `MOST_COPIES`.
    let mut clones: Vec<super::bodies::Specialized> = Vec::new();
    // Each `for-in` a solve proves enumerates a literal's keys unrolls, and the program is solved again.
    let mut enumerations: Vec<super::enumerate::Enumeration> = Vec::new();
    // Each literal default a solve proves a callee overwrites first is dead, and the program is solved again.
    let mut overwrites: Vec<super::overwritten::Overwritten> = Vec::new();
    // The enumerations a retry over more copies kept (`enumerate::carried`), and the function count their classes
    // were counted past, until the next bodies renumber them.
    let (mut carried, mut counted): (Vec<super::enumerate::Enumeration>, Option<usize>) =
        (Vec::new(), None);
    // Why the solve before boxing declined, once it boxes.
    let mut unboxed: Option<String> = None;
    let first = loop {
        let mut splits = Vec::new();
        let bodies = super::bodies::Bodies::of(program, &clones)
            .split_folded(program)
            .unrolled(program)
            .enumerated(program, &enumerations);
        if let Some(from) = counted.take() {
            super::enumerate::renumbered(&mut enumerations, (from, bodies.count()));
            carried.clone_from(&enumerations);
        }
        let kept = super::enumerate::carried(&bodies, &enumerations);
        let count = bodies.count();
        super::enumerate::take();
        super::overwritten::take();
        match analyze_bodies(program, bodies.overwriting(&overwrites), &mut splits) {
            Ok(analysis) if super::enumerate::unrolled_as_proved(&analysis, &carried) => {
                break analysis
            }
            // A carried unroll the solve did not hold proven is proved again over these copies.
            Ok(_) => (enumerations.clear(), carried.clear()).1,
            Err(reason) if exhausted() && super::dynamic::admitted() => return Err(reason),
            Err(_) if !exhausted() && proved(&mut enumerations, &mut overwrites) => {}
            Err(reason) => {
                splits.retain(|split| !clones.contains(split));
                let copies = super::bodies::copies_of(&clones).len()
                    + super::bodies::copies_of(&splits).len();
                // Where copies cannot make the kinds agree, the program is solved again from no copies with the
                // disagreements boxed (`dynamic`): its copies split only what boxing cannot join.
                let spent = exhausted() || splits.is_empty() || copies > MOST_COPIES;
                if spent && !super::dynamic::admitted() {
                    super::dynamic::admit(true);
                    unboxed = Some(reason);
                    (clones, enumerations, carried, overwrites, counted) =
                        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), None);
                    fund_at(
                        instructions,
                        quench_runtime::vm::tier_policy::RESIDUAL_BOXED_WORK_PER_INSTRUCTION,
                    );
                    continue;
                }
                if spent {
                    return Err(match unboxed.take() {
                        Some(unboxed) => format!("{unboxed}; boxed: {reason}"),
                        None => reason,
                    });
                }
                clones.extend(splits);
                // A copy renumbers the classes an enumeration names: the program's own keep theirs, shifted.
                (enumerations, counted) = (kept, Some(count));
            }
        }
    };
    // The solve over the unrolled bodies proves each enumerated class keeps its literal's keys; its classes are the
    // requesting solve's, as an unroll adds no literal.
    if !enumerations
        .iter()
        .all(|e| super::enumerate::kept(&first.facts, e.class, &e.atoms))
    {
        return Err("a store adds a key to an object a for-in enumerated".into());
    }
    let reproved = super::overwritten::take();
    if !overwrites.iter().all(|o| reproved.contains(o)) {
        return Err("a literal default the solve held dead no callee overwrote".into());
    }
    let mut solved = super::refine::refined(program, (&clones, &enumerations, &overwrites), first);
    super::loop_version::summarize_all(
        (program, &solved.bodies),
        &mut solved.functions,
        &solved.facts,
    );
    super::unread::fold_unread(program, &mut solved);
    // The joins past the solve (the emitter's) stop at thresholds again.
    WIDENING.with(|cell| cell.set(Widening::Every));
    solved.facts.restarts = super::heap::assumed();
    Ok(solved)
}

/// Adds the enumerations and overwrites the last solve proved to `enumerations` and `overwrites`: whether it added one.
fn proved(
    enumerations: &mut Vec<super::enumerate::Enumeration>,
    overwrites: &mut Vec<super::overwritten::Overwritten>,
) -> bool {
    let mut added = proved_enumerations(enumerations);
    for overwrite in super::overwritten::take() {
        if !overwrites.contains(&overwrite) {
            (overwrites.push(overwrite), added = true).1;
        }
    }
    added
}

/// Adds the enumerations the last solve proved (`enumerate::take`) to `enumerations`: whether it added one.
/// A later proof of a loop replaces an earlier one.
fn proved_enumerations(enumerations: &mut Vec<super::enumerate::Enumeration>) -> bool {
    let mut added = false;
    for enumeration in super::enumerate::take() {
        let held = enumerations
            .iter_mut()
            .find(|e| (e.function, e.pc) == (enumeration.function, enumeration.pc));
        match held {
            Some(held) if *held == enumeration => {}
            Some(held) => (*held, added) = (enumeration, true),
            None => (enumerations.push(enumeration), added = true).1,
        }
    }
    added
}

/// `lower` of the analysis of the program `specialized` makes. Where the lowering declines a union whose classes keep
/// a field at different places, the same analysis lowers again with its layouts aligned (`union::align_fields`): the
/// layout is the one fact the alignment changes, so no solve runs twice. A program that lowers as it is keeps its
/// layout.
pub(super) fn lowered<T>(
    specialized: impl FnOnce() -> Result<ResidualProgram, String>,
    host: Host,
    lower: impl Fn(&ResidualProgram, &Analysis) -> Result<T, String>,
) -> Result<T, String> {
    let mut program = specialized()?;
    let mut analysis = analyze(&mut program, host)?;
    match lower(&program, &analysis) {
        // A lowering that found a split field (`Analysis::split_fields`) asks for aligned layouts.
        Err(_) if analysis.split_fields.get() => {
            super::union::align_fields(&mut analysis.facts, &analysis.functions);
            analysis.split_fields.set(false);
            lower(&program, &analysis)
        }
        built => built,
    }
}

/// Unsets the parameters and `this` of each function but the entry that no call of the round targets: a call that a
/// split moved to a copy no longer joins into it, so its join holds no stale kind. A function with calls keeps its
/// joins (`enter`), which only grow.
fn reset_uncalled(functions: &mut [Option<FunctionKinds>], entry: u32, called: &[u32]) -> bool {
    let mut changed = false;
    for (index, slot) in functions.iter_mut().enumerate() {
        let uncalled = index != entry as usize && !called.contains(&(index as u32));
        if let (true, Some(known)) = (uncalled, slot.as_mut()) {
            let unset =
                known.this == Val::Unset && known.params.iter().all(|param| *param == Val::Unset);
            changed |= !unset;
            known.params = vec![Val::Unset; known.params.len()];
            known.this = Val::Unset;
        }
    }
    changed
}

/// The kinds of `program` with its functions' instructions `bodies`.
pub(super) fn analyze_bodies(
    program: &ResidualProgram,
    bodies: super::bodies::Bodies,
    splits: &mut Vec<super::bodies::Specialized>,
) -> Result<Analysis, String> {
    let entry = module_body(program)?;
    let mut functions: Vec<Option<FunctionKinds>> = vec![None; bodies.count()];
    let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
    *functions.get_mut(entry as usize).ok_or("no module body")? =
        Some(FunctionKinds::called(params, Val::Undefined));
    let mut facts = super::heap::Facts::new(bodies.count(), bodies.classes(), entry);
    super::heap::share_prototypes(&mut facts, bodies.copy_origins());
    super::stdin_lines::link(program, entry, &mut facts);
    let mut reach = Reach::default();
    let mut reuse = super::reuse::Reuse::default();
    for round in 0..MOST_ROUNDS {
        reach.observe(round, functions.iter().flatten().count());
        reuse.observe(&facts, WIDENING.with(std::cell::Cell::get));
        let mut out = Out {
            calls: Vec::new(),
            facts: facts.clone(),
        };
        // A copy makes no closure, so it takes the maker of the function it copies (`Facts::bound`, `scopes`).
        for (copy, origin) in bodies.copy_origins() {
            out.facts.parents[copy] = facts.parents[origin];
        }
        let solved = solve_round(
            (program, &bodies),
            &mut functions,
            &facts,
            &mut out,
            &mut reuse,
            (splits, round < EXACT_ARGUMENT_ROUNDS),
        )?;
        let calls = std::mem::take(&mut out.calls);
        let entered = enter_calls(
            (program, &bodies, entry, &out.facts),
            &mut functions,
            calls,
            (splits, round < EXACT_ARGUMENT_ROUNDS),
            &mut reuse,
        )?;
        // Past the exact rounds, a clash that names a copy the bodies lack decides the retry over copies (`analyze`):
        // the rounds left would settle kinds it discards.
        if round >= EXACT_ARGUMENT_ROUNDS && bodies.lacks_copy(splits) && !super::dynamic::admitted() {
            return Err("calls of a function clash: each site takes a copy".into());
        }
        let mut changed = solved || entered;
        super::union::link_arrays(&functions, &mut out.facts);
        changed |= out.facts != facts;
        facts = out.facts;
        // The first fixpoint has joined every store: the rounds go on with absent fields read as `undefined`.
        if !changed && !facts.settled {
            facts.settled = true;
            continue;
        }
        if !changed {
            refused(&functions)?;
            super::stdin_lines::confined(program, &bodies, &functions, &facts)?;
            super::regions::mark_regions(&bodies, &mut functions, &facts);
            let tagged = super::union::tagged(&functions, &facts);
            let closure_tags = closure_tags(&functions, &facts)?;
            return Ok(Analysis {
                entry,
                bodies,
                functions,
                facts,
                tagged,
                closure_tags,
                split_fields: std::cell::Cell::new(false),
            });
        }
    }
    // The refusals of the last round, where it holds any, name what kept the kinds from settling as well.
    refused(&functions)?;
    Err("the kinds did not settle".into())
}

/// Takes `values` from the analysis's work budget, or declines the compile once it is spent.
fn spend(values: usize) -> Result<(), String> {
    WORK_LEFT.with(|left| match left.get().checked_sub(values as u64) {
        Some(rest) => Ok(left.set(rest)),
        None => {
            left.set(0);
            Err("the analysis spent its work budget".into())
        }
    })
}

/// Sets the work budget of a solve over `instructions` bytecodes (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`).
pub(super) fn fund(instructions: usize) {
    fund_at(instructions, quench_runtime::vm::tier_policy::RESIDUAL_WORK_PER_INSTRUCTION);
}

/// Sets the work budget of a solve over `instructions` bytecodes at `per_instruction` units each.
fn fund_at(instructions: usize, per_instruction: u64) {
    WORK_LEFT.with(|left| left.set(instructions as u64 * per_instruction));
}

/// Whether the analysis has spent its work budget (`spend`).
pub(super) fn exhausted() -> bool {
    WORK_LEFT.with(std::cell::Cell::get) == 0
}

/// Every refusal of the settled `functions` at once (`FunctionKinds::refusals`), so one compile names each blocker.
fn refused(functions: &[Option<FunctionKinds>]) -> Result<(), String> {
    let refusals: Vec<&str> = functions
        .iter()
        .flatten()
        .flat_map(|kinds| kinds.refusals.iter().map(String::as_str))
        .collect();
    match refusals.is_empty() {
        true => Ok(()),
        false => Err(refusals.join("; ")),
    }
}

/// The functions a solve has reached and the round that last reached a new one, which the widening stage counts
/// from (`Widening`).
#[derive(Default)]
struct Reach {
    functions: usize,
    since: usize,
}

/// Enters each of a round's `calls` (`enter`, with exact arguments where `exact`) and resets the functions none of
/// them called (`reset_uncalled`), telling `reuse` of each signature that changed: whether a function's kinds changed.
fn enter_calls(
    (program, bodies, entry, facts): (
        &ResidualProgram,
        &super::bodies::Bodies,
        u32,
        &super::heap::Facts,
    ),
    functions: &mut [Option<FunctionKinds>],
    calls: Vec<Call>,
    (splits, exact): (&mut Vec<super::bodies::Specialized>, bool),
    reuse: &mut super::reuse::Reuse,
) -> Result<bool, String> {
    let before = super::reuse::signatures(functions);
    let called: Vec<u32> = calls.iter().map(|call| call.0).collect();
    let mut changed = false;
    for call in calls.iter().cloned() {
        changed |= enter(functions, call, (program, bodies, facts), splits, exact)?;
    }
    group_sites(functions, &calls, (program, bodies, facts), splits);
    changed |= reset_uncalled(functions, entry, &called);
    let after = super::reuse::signatures(functions);
    for (at, _) in before
        .iter()
        .zip(&after)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
    {
        reuse.signature_changed(at);
    }
    Ok(changed)
}

/// Solves each reached function once, in order, over the round's `facts`: a function none of whose inputs changed
/// since its last solve takes that solve's kinds and calls (`reuse::Reuse`). Whether any solve changed its function.
fn solve_round(
    (program, bodies): (&ResidualProgram, &super::bodies::Bodies),
    functions: &mut [Option<FunctionKinds>],
    facts: &super::heap::Facts,
    out: &mut Out,
    reuse: &mut super::reuse::Reuse,
    (splits, exact): (&mut Vec<super::bodies::Specialized>, bool),
) -> Result<bool, String> {
    let mut pass: Vec<usize> = (0..functions.len())
        .filter(|at| functions[*at].is_some())
        .collect();
    let mut changed = false;
    while !pass.is_empty() {
        let first_call = out.calls.len();
        changed |= solve_pass((program, bodies), &pass, functions, facts, out, reuse)?;
        pass = reach_callees(
            functions,
            &out.calls[first_call..],
            (program, bodies, facts),
            (splits, exact),
        )?;
        changed |= !pass.is_empty();
    }
    Ok(changed)
}

/// Solves each function of `pass` once, in order (`solve_round`): whether a function's kinds changed.
fn solve_pass(
    (program, bodies): (&ResidualProgram, &super::bodies::Bodies),
    pass: &[usize],
    functions: &mut [Option<FunctionKinds>],
    facts: &super::heap::Facts,
    out: &mut Out,
    reuse: &mut super::reuse::Reuse,
) -> Result<bool, String> {
    let mut changed = false;
    for &index in pass {
        let Some(current) = functions[index].as_ref() else {
            continue;
        };
        if let Some(calls) = reuse.hit(index, current) {
            out.calls.extend_from_slice(calls);
            continue;
        }
        let first = out.calls.len();
        super::reuse::take_reads();
        let mut solved = solve((program, bodies), index, current, functions, facts, out)?;
        let reads = super::reuse::take_reads();
        // A late round widens what a function answers against its last answer, as it widens its joins: a recursion
        // whose result grows a step a round (`1 + f(tail)`) would otherwise never settle.
        if WIDENING.with(std::cell::Cell::get) != Widening::Every {
            solved.returns = current.returns.join(&solved.returns);
            solved.throws = current.throws.join(&solved.throws);
        }
        // The solve read the signatures as they stood before its own: a change of its own is one it did not read.
        let signed = (&solved.returns, &solved.throws) != (&current.returns, &current.throws);
        reuse.keep(
            index,
            (facts, bodies.captures(index as u32)),
            &solved,
            (out.calls[first..].to_vec(), reads),
        );
        if signed {
            reuse.signature_changed(index);
        }
        changed |= solved != *current;
        functions[index] = Some(solved);
    }
    Ok(changed)
}

/// The functions a pass's `calls` reach that no call reached before, entered with every one of those calls: they are
/// solved in the same round, over their whole input, rather than in the next. Discovery then takes one round per pass,
/// not per call depth, and the late widening (`Reach`) starts once the reachable functions are known. An entry into an
/// unreached function records the clashes between its callers as the round's end would (`enter`), which enters every
/// call again (`enter_calls`), a join that keeps them.
fn reach_callees(
    functions: &mut [Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &super::bodies::Bodies,
        &super::heap::Facts,
    ),
    (splits, exact): (&mut Vec<super::bodies::Specialized>, bool),
) -> Result<Vec<usize>, String> {
    let fresh: Vec<usize> = calls
        .iter()
        .map(|call| call.0 as usize)
        .filter(|callee| functions.get(*callee).is_some_and(Option::is_none))
        .collect();
    for call in calls
        .iter()
        .filter(|call| fresh.contains(&(call.0 as usize)))
    {
        enter(
            functions,
            call.clone(),
            (program, bodies, facts),
            splits,
            exact,
        )?;
    }
    let mut reached = fresh;
    reached.sort_unstable();
    reached.dedup();
    Ok(reached)
}

impl Reach {
    /// Notes that round `round` starts with `functions` reached, and sets its widening stage.
    fn observe(&mut self, round: usize, functions: usize) {
        use quench_runtime::vm::tier_policy::{RESIDUAL_THRESHOLD_ROUNDS, RESIDUAL_WIDTH_ROUNDS};
        if functions != self.functions {
            (self.functions, self.since) = (functions, round);
        }
        let stage = match round - self.since {
            past if past < RESIDUAL_THRESHOLD_ROUNDS => Widening::Every,
            past if past < RESIDUAL_WIDTH_ROUNDS => Widening::Compared,
            _ => Widening::Width,
        };
        WIDENING.with(|cell| cell.set(stage));
    }
}

/// The parameters of `function` no register homes (`unfold::parameter_homes`): each is the local slot of its index.
pub(super) fn unhomed(function: &quench_runtime::bytecode::Function) -> Vec<u16> {
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    (0..function.params)
        .filter(|argument| !homes.iter().any(|(homed, _)| homed == argument))
        .collect()
}

/// Whether an argument that `before` held and `after` passes could take a copy of the callee: it joins the parameter to
/// no kind, where both are kinds, or it is a closure other than the one the callee's other calls pass (a Static input:
/// Futamura's residual is one per closure, so a class a maker builds from it is that closure's own), or an object of a
/// class that replaces a prototype where the parameter joins other values (a copy per class keeps each replacement one
/// class's). `this` is an input as the arguments are.
fn differs(
    facts: &super::heap::Facts,
    joined: &Val,
    before: Option<&Val>,
    after: Option<&Val>,
) -> bool {
    match (before, after) {
        (Some(Val::Closure(a)), Some(Val::Closure(b))) => a != b,
        (Some(_), Some(Val::Object(class))) if facts.prototype_objects.contains(class) => {
            *joined != Val::Object(*class)
        }
        (None | Some(Val::Unset | Val::Top), _) | (_, None | Some(Val::Unset | Val::Top)) => false,
        // A join the old analysis left at `Top` (an array union is that join, of several sites) splits the callee.
        _ => matches!(joined, Val::Top | Val::Arrays(_)),
    }
}

/// Joins `call`'s arguments and `this` into its callee's: whether they changed.
fn enter(
    functions: &mut [Option<FunctionKinds>],
    (callee, arguments, this, site): Call,
    (program, bodies, facts): (
        &ResidualProgram,
        &super::bodies::Bodies,
        &super::heap::Facts,
    ),
    splits: &mut Vec<super::bodies::Specialized>,
    exact: bool,
) -> Result<bool, String> {
    super::stdin_lines::passed(arguments.iter().chain([&this]))?;
    let slot = functions
        .get_mut(callee as usize)
        .ok_or("a call to no function")?;
    let known = slot.get_or_insert_with(|| FunctionKinds::called(Vec::new(), Val::Unset));
    let params: Vec<Val> = (0..arguments.len().max(known.params.len()))
        .map(|at| {
            let (param, argument) = (
                known.params.get(at).unwrap_or(&Val::Unset),
                &arguments.get(at).map_or(Val::Undefined, Val::as_word),
            );
            if exact {
                param.hull(argument)
            } else {
                param.join(argument)
            }
        })
        .collect();
    let clashes = params
        .iter()
        .enumerate()
        .any(|(at, joined)| differs(facts, joined, known.params.get(at), arguments.get(at)))
        || differs(
            facts,
            &known.this.join(&this),
            Some(&known.this),
            Some(&this),
        );
    let target = site.filter(|_| clashes).and_then(|(caller, pc)| {
        Some((
            caller,
            pc,
            copy_target((program, bodies, facts), caller, callee)?,
        ))
    });
    if let Some((caller, pc, (callee, maker))) = target {
        let split = super::bodies::Specialized {
            caller,
            pc,
            callee,
            group: (caller, pc),
            argc: None,
            maker,
        };
        if !splits.contains(&split) {
            splits.push(split);
        }
    }
    let this = known.this.join(&this);
    let argc = known.argc.with(arguments.len());
    let plain = known.plain || !constructs(bodies, site);
    let changed =
        (&params, &this, argc, plain) != (&known.params, &known.this, known.argc, known.plain);
    (known.params, known.this, known.argc, known.plain) = (params, this, argc, plain);
    Ok(changed)
}

/// How a call of `callee` from `caller` names the copy it may run as (`Specialized`, `Bodies::split_target`): a program
/// function, or a closure a copy makes, that is not the caller itself and may be copied (`Bodies::specializable`).
pub(super) fn copy_target(
    (program, bodies, facts): (
        &ResidualProgram,
        &super::bodies::Bodies,
        &super::heap::Facts,
    ),
    caller: u32,
    callee: u32,
) -> Option<(u32, Option<u32>)> {
    (caller != callee && bodies.specializable(program, callee, facts))
        .then(|| bodies.split_target(callee))
        .flatten()
}

/// The kinds a group of calls holds once one more call joins it: `this`, then the arguments (`undefined` past the
/// last), each joined with the call's own; `None` where a kind joins to `Top`.
fn fold_kinds(kinds: &[Val], this: &Val, arguments: &[Val]) -> Option<Vec<Val>> {
    let kind = |at: usize| match at {
        0 => this,
        at => arguments.get(at - 1).unwrap_or(&Val::Undefined),
    };
    (0..kinds.len().max(arguments.len() + 1))
        .map(|at| {
            let joined = kinds.get(at).unwrap_or(&Val::Undefined).join(kind(at));
            (joined != Val::Top).then_some(joined)
        })
        .collect()
}

/// A group of split sites: its callee, the argument count its sites pass (0 where the callee reads no arguments), its
/// kinds (`this`, then the arguments), and its first site.
type Group = (u32, usize, Vec<Val>, (u32, u32));

/// The group a call of `callee` joins: the first of its callee's groups that passes the call's count and whose kinds
/// the call folds into without `Top`, widened by the call; else a new group the call starts. The count is part of the
/// key, so a group never mixes counts. Returns the group's first site.
fn join_group(
    groups: &mut Vec<Group>,
    (callee, count, this, arguments, site): (u32, usize, &Val, &[Val], (u32, u32)),
) -> (u32, u32) {
    let joined = groups.iter_mut().find_map(|(group, passed, kinds, first)| {
        if *group != callee || *passed != count {
            return None;
        }
        let folded = fold_kinds(kinds, this, arguments)?;
        *kinds = folded;
        Some(*first)
    });
    joined.unwrap_or_else(|| {
        let kinds = std::iter::once(this.clone())
            .chain(arguments.iter().cloned())
            .collect();
        groups.push((callee, count, kinds, site));
        site
    })
}

/// Whether the call at `site` constructs: a call with no site (a forwarded or bound one) is taken as plain.
fn constructs(bodies: &super::bodies::Bodies, site: Option<(u32, u32)>) -> bool {
    site.is_some_and(|(caller, pc)| {
        bodies
            .code(caller)
            .get(pc as usize)
            .is_some_and(|call| quench_runtime::staged::meaning::is_construct(*call))
    })
}

/// Whether `callee` makes a closure whose prototype two replacements set to different objects (`Facts::clashed`).
fn makes_clashed_class(
    bodies: &super::bodies::Bodies,
    facts: &super::heap::Facts,
    callee: u32,
) -> bool {
    bodies
        .made(callee)
        .iter()
        .any(|closure| facts.clashed.contains(closure))
}

/// The callees whose `calls` pass several argument counts.
fn varying_counts(calls: &[Call], functions: usize) -> quench_runtime::bitset::BitSet {
    let mut first: Vec<Option<usize>> = vec![None; functions];
    let mut varying = quench_runtime::bitset::BitSet::new(functions);
    for (callee, arguments, ..) in calls {
        match first.get_mut(*callee as usize) {
            Some(Some(count)) if *count != arguments.len() => {
                varying.insert(*callee as usize);
            }
            Some(slot @ None) => *slot = Some(arguments.len()),
            _ => {}
        }
    }
    varying
}

/// Regroups the split sites of each callee that needs them this round: one whose parameters or `this` joined to `Top`
/// (its sites join by kinds), and one that reads its arguments and whose calls pass several counts (its sites join by
/// count, and by kinds within a count). A site joins the first group of its callee that holds its count and whose kinds
/// fold with its own without `Top`, else starts one. The callee then runs as one copy per group (`Specialized`).
fn group_sites(
    functions: &[Option<FunctionKinds>],
    calls: &[Call],
    (program, bodies, facts): (
        &ResidualProgram,
        &super::bodies::Bodies,
        &super::heap::Facts,
    ),
    splits: &mut Vec<super::bodies::Specialized>,
) {
    let clashing = |callee: u32| {
        functions
            .get(callee as usize)
            .and_then(Option::as_ref)
            .is_some_and(|known| {
                known
                    .params
                    .iter()
                    .chain([&known.this])
                    .any(|kind| *kind == Val::Top)
            })
    };
    let varying = varying_counts(calls, bodies.count());
    let varies = |callee: u32| varying.contains(callee as usize);
    let replacing = facts.replacing_classes();
    let mut groups: Vec<Group> = Vec::new();
    let mut grouped: Vec<super::bodies::Specialized> = Vec::new();
    for (callee, arguments, this, site) in calls {
        let Some((caller, pc)) = *site else { continue };
        let reads = bodies.reads_arguments(*callee);
        // A maker of a class whose prototype clashes, or a `for-in` (`enumerate`), runs as one copy per site: each makes
        // a class of its own, or enumerates its own literal's keys.
        let maker = makes_clashed_class(bodies, facts, *callee)
            || replacing.contains(*callee as usize)
            || bodies.enumerates(*callee);
        let needed = maker || clashing(*callee) || (reads && varies(*callee));
        let Some((target, copy_maker)) =
            copy_target((program, bodies, facts), caller, *callee).filter(|_| needed)
        else {
            continue;
        };
        let count = if reads { arguments.len() } else { 0 };
        let group = if maker {
            (caller, pc)
        } else {
            join_group(&mut groups, (*callee, count, this, arguments, (caller, pc)))
        };
        let argc = reads.then(|| arguments.len() as u16);
        grouped.push(super::bodies::Specialized {
            caller,
            pc,
            callee: target,
            group,
            argc,
            maker: copy_maker,
        });
    }
    let regrouped: Vec<(u32, Option<u32>)> = grouped
        .iter()
        .map(|split| (split.callee, split.maker))
        .collect();
    splits.retain(|split| !regrouped.contains(&(split.callee, split.maker)));
    for split in grouped {
        if !splits.contains(&split) {
            splits.push(split);
        }
    }
}

/// The function a CommonJS wrapper's program makes and returns as its module body
/// (`host::shared_vm::commonjs::WRAPPER_PREFIX`).
fn module_body(program: &ResidualProgram) -> Result<u32, String> {
    // An ES module's body is the program's own function.
    if program.kind == quench_runtime::bytecode::ProgramKind::Module {
        return Ok(0);
    }
    let code: Vec<WideInstruction> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..]
            if is_make_closure_opcode(*make)
                && rest
                    .iter()
                    .all(|i| is_load_const_opcode(*i) || is_return_opcode(*i)) =>
        {
            Ok(make.imm())
        }
        _ => Err("a program that is not one module body".into()),
    }
}

/// What `transfer` reads beside the instruction: the program and the functions solved so far.
pub(super) struct Context<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) bodies: &'a super::bodies::Bodies,
    pub(super) functions: &'a [Option<FunctionKinds>],
    pub(super) registers: usize,
    /// The function the instruction is in, and its `this`.
    pub(super) function: u32,
    pub(super) this: &'a Val,
    /// The heap's facts as the last round left them.
    pub(super) facts: &'a super::heap::Facts,
}

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
struct Worklist {
    pending: Vec<usize>,
    queued: Vec<u64>,
}

impl Worklist {
    /// A worklist for `len` instructions that starts with the entry, instruction 0.
    fn starting(len: usize) -> Self {
        Self {
            pending: vec![0],
            queued: vec![0; len.div_ceil(BITS)],
        }
    }

    /// Queues `pc` unless it already waits.
    fn push(&mut self, pc: usize) {
        let (word, mask) = bit(pc);
        if self.queued[word] & mask == 0 {
            self.queued[word] |= mask;
            self.pending.push(pc);
        }
    }

    /// The instruction to transfer next, now no longer queued.
    fn pop(&mut self) -> Option<usize> {
        let pc = self.pending.pop()?;
        let (word, mask) = bit(pc);
        self.queued[word] &= !mask;
        Some(pc)
    }
}

/// The bits of a queued-pc word.
const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
fn solve(
    (program, bodies): (&ResidualProgram, &super::bodies::Bodies),
    index: usize,
    current: &FunctionKinds,
    functions: &[Option<FunctionKinds>],
    facts: &super::heap::Facts,
    out: &mut Out,
) -> Result<FunctionKinds, String> {
    let params = &current.params;
    let function = program.function(bodies.origin(index as u32));
    // A `catch` is reached from what its range may raise (`raised`). A `finally` runs on the normal exit too,
    // through its return routing, which no row states, so it declines.
    let finally = function
        .handlers
        .iter()
        .any(|handler| handler.return_target.is_some());
    let resumable = super::stdin_lines::plain_async(function);
    if function.is_async && !resumable {
        return Err(format!(
            "function {index} is async, and no build-time run proved standard input its sole pending source"
        ));
    }
    if function.rest || function.is_generator || (finally && !resumable) {
        return Err(format!("function {index} is not a plain function"));
    }
    let code = bodies.code(index as u32);
    let registers = bodies.registers(index as u32);
    let cx = Context {
        program,
        bodies,
        functions,
        registers,
        function: index as u32,
        this: &current.this,
        facts,
    };
    let mut entry = vec![Val::Undefined; registers + usize::from(function.locals)];
    // Past the locals, what each capture last read or wrote (`heap::capture_home`): nothing known at entry.
    entry.resize(
        entry.len() + cx.bodies.captures(cx.function).len(),
        Val::Top,
    );
    // Past the captures, what each field of `this` holds and whether this activation stored it (`heap::this_home`).
    entry.extend(super::heap::entry_fields(
        facts,
        &current.this,
        cx.bodies.this_fields(cx.function),
    ));
    // Only the declared parameters take a register: the arguments past them (a function that reads `arguments`) are
    // read by `ArgumentGet` alone, and must not overwrite the locals and captures past the registers.
    let declared = usize::from(function.params);
    for (slot, param) in entry.iter_mut().zip(params.iter().take(declared)) {
        *slot = param.clone();
    }
    // A parameter no register homes is its local slot's, in the frame or the environment its closures capture.
    for argument in unhomed(function) {
        if let Some(param) = params.get(usize::from(argument)) {
            if let Some(local) = entry.get_mut(registers + usize::from(argument)) {
                *local = param.clone();
            }
            out.facts
                .store_env(index as u32, usize::from(argument), param);
        }
    }
    let held = super::states::States::estimate(code.len(), entry.len());
    if held > STATE_LIMIT.with(std::cell::Cell::get) {
        WORK_LEFT.with(|left| left.set(0));
        return Err(format!(
            "function {index}'s states would hold {held} values ({} pcs of {registers} registers, {} locals, {} captures, \
             {} slots in all), past the program's budget",
            code.len(),
            function.locals,
            cx.bodies.captures(cx.function).len(),
            entry.len(),
        ));
    }
    let mut states = super::states::States::new(code.len(), entry.len());
    let mut tables = vec![LeTable::default(); code.len()];
    let handlers = function.handlers.iter().map(|handler| handler.target as usize);
    let mut heads = super::heads::Heads::new(code, handlers, trails::indexed_keys(&cx, code));
    let mut returns = Val::Unset;
    let mut throws = Val::Unset;
    let mut work = Worklist::starting(code.len());
    let mut refusals = Vec::new();
    states.set(0, &entry);
    // The point's state the instruction steps, and the one it started from: buffers each step refills.
    let (mut state, mut before) = (Vec::new(), Vec::new());
    // The successor the last step left `state` as the kinds of (`propagate`): popped next, it needs no reload.
    let mut held = None;
    while let Some(pc) = work.pop() {
        if held.take() != Some(pc) && !states.load(pc, &mut state) {
            return Err("an unreached instruction was queued".into());
        }
        spend(state.len())?;
        // What the instruction may raise goes to the handler that protects it, with the state before it, or leaves
        // the function.
        // The staged operation the record performs, decoded once for the step (`Operation::of`).
        let operation = Operation::<u64, ()>::of(code[pc].split_return().0);
        let thrown = match raised(&cx, &state, pc, (code[pc], operation.as_ref())) {
            Ok(thrown) => thrown,
            Err(reason) => {
                refusals.push(format!("{reason} (function {index} pc {pc})"));
                continue;
            }
        };
        if let Some(thrown) = thrown {
            match handler(function, pc) {
                Some(handler) => {
                    let mut caught = state.clone();
                    // A call's throw comes back after the callee ran: what it may have written is the heap's.
                    if code[pc].op().control_flow_layout()
                        == quench_runtime::bytecode::ControlFlowLayout::Call
                    {
                        super::heap::called_out(&cx, &mut caught, &mut out.facts);
                    }
                    let slot = match handler.slot {
                        Some(quench_runtime::bytecode::ThrownValueSlot::Register(register)) => {
                            Some(usize::from(register))
                        }
                        Some(quench_runtime::bytecode::ThrownValueSlot::Local(local)) => {
                            Some(registers + usize::from(local))
                        }
                        None => None,
                    };
                    if let Some(slot) = slot {
                        unbind(&mut caught, slot);
                        *caught
                            .get_mut(slot)
                            .ok_or("a thrown value past the frame")? = thrown;
                    }
                    let target = handler.target as usize;
                    if target >= states.len() {
                        return Err("a handler past the function".into());
                    }
                    let (changed, _) = states.join(target, &caught, Val::join);
                    // A handler is entered from any point its range raises at, so it holds no relation.
                    if changed || !tables[target].is_empty() {
                        tables[target] = LeTable::default();
                        work.push(target);
                    }
                }
                // A throw leaves the activation as a return does: its stores are published (`heap::publish`).
                None => {
                    let mut leaving = state.clone();
                    super::heap::publish(&cx, &mut leaving, &mut out.facts);
                    throws = throws.join(&thrown);
                }
            }
        }
        // A read of an unbound name raises, a field read of `null` or `undefined` faults, and a trap restarts the run as
        // the engine's: nothing runs past any.
        if raises_unbound(code[pc])
            || super::ops::faults(&state, code[pc])
            || super::ops::traps(&cx, &state, code[pc])
        {
            continue;
        }
        let mut rels = tables[pc].clone();
        // Only a point that holds rows settles them, so only it keeps the state it started from.
        if rels.is_empty() {
            before.clear();
        } else {
            before.clone_from(&state);
        }
        let returned = match transfer(
            &cx,
            pc,
            (code[pc], operation.as_ref()),
            &mut state,
            &rels,
            out,
        ) {
            Ok(returned) => returned,
            Err(reason) => {
                let name = function
                    .name
                    .and_then(|atom| cx.program.atoms.get(atom as usize))
                    .map_or("<anonymous>", |name| name.as_ref());
                refusals.push(format!(
                    "{reason} (function {index} {name} pc {pc} {:?})",
                    code[pc].op()
                ));
                // The refusal fails the solve, which goes on only to find what the code past it calls: a store writes
                // no register, so the state it started from flows on, and the copies those calls take join this retry
                // rather than one retry each.
                if code[pc].written_registers().next().is_none() && !code[pc].split_return().1 {
                    states.load(pc, &mut state);
                    held = propagate(
                        &cx,
                        (&mut work, &mut states, &mut tables, &mut heads),
                        (pc, code[pc]),
                        (&state, &rels),
                    )?;
                }
                continue;
            }
        };
        trails::settle(&cx, pc, code[pc], (&before, &state), &mut rels);
        // Whatever leaves the activation by a return, a value's or a store's that returns, publishes its stores.
        if returned.is_some() || code[pc].split_return().1 {
            super::heap::publish(&cx, &mut state, &mut out.facts);
        }
        match returned {
            Some(value) => returns = returns.join(&value),
            None => {
                held = propagate(
                    &cx,
                    (&mut work, &mut states, &mut tables, &mut heads),
                    (pc, code[pc]),
                    (&state, &rels),
                )?;
            }
        }
    }
    if resumable {
        super::stdin_lines::unrouted(function, code, &states)
            .map_err(|reason| format!("{reason} (function {index})"))?;
    }
    let state_unions = super::union::last_distinct(
        states
            .values()
            .filter_map(super::union::array_union)
            .collect(),
    );
    Ok(FunctionKinds {
        params: params.to_vec(),
        this: current.this.clone(),
        argc: current.argc,
        plain: current.plain,
        returns,
        throws,
        states,
        relations: tables,
        region: false,
        loops: Vec::new(),
        refusals,
        state_unions,
    })
}

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed. The last successor queued whose kinds are now `state` itself, unnarrowed, which
/// `state` already holds when it is popped next.
fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<Option<usize>, String> {
    let (after, mut held) = (state, None);
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    for next in targets {
        let jumps = next != pc + 1;
        let Some(narrowed) = super::heap::narrowed(cx, state, (pc, instruction), jumps) else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) = super::ops::bounded(cx, &narrowed, (pc, instruction), jumps) else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        // Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
        let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::head_join } else { Val::hull };
        if next >= states.len() {
            return Err("a jump past the function".into());
        }
        let table = heads.arriving(
            rels,
            state,
            (pc, next),
            states.reached(next).then(|| &tables[next]),
        );
        // A pc one edge enters holds the state that edge brings: the edge's state only grows, so the join is the state.
        let (changed, exact) = match heads.entered_once(next) {
            true => (states.set(next, state), (true, true)).1,
            false => states.join(next, state, combine),
        };
        if changed | table.is_some() {
            work.push(next);
            held = (exact && std::ptr::eq(state, after)).then_some(next);
        }
        if let Some(table) = table {
            tables[next] = table;
        }
    }
    Ok(held)
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
type Points<'a> = (
    &'a mut Worklist,
    &'a mut super::states::States,
    &'a mut [LeTable],
    &'a super::heads::Heads,
);

/// The value of `operand` in `state`.
pub(super) fn operand(cx: &Context<'_>, state: &[Val], operand: Operand) -> Result<Val, String> {
    match operand.kind() {
        Some(OperandKind::Register) => {
            let register = usize::from(
                operand
                    .register_index()
                    .ok_or("a register operand without its register")?,
            );
            state
                .get(register)
                .cloned()
                .ok_or_else(|| "a register past the frame".into())
        }
        Some(OperandKind::Constant) => Ok(constant(cx.program, usize::from(operand.payload()))),
        _ => Err("an operand that is neither a register nor a constant".into()),
    }
}

/// The kind of the Number `number`: an int32's singleton, NaN's Number, or any other's one-point interval.
pub(super) fn number_kind(number: f64) -> Val {
    match number {
        number if is_int32(number) => integer(number),
        number if number.is_nan() => Val::Number,
        number => Val::real(number, number, number == 0.0 && number.is_sign_negative()),
    }
}

/// The value of the program's constant `index`.
pub(super) fn constant(program: &ResidualProgram, index: usize) -> Val {
    match program.constants.get(index) {
        Some(Constant::Number(number)) => number_kind(*number),
        Some(Constant::String(text)) => Val::Text(text.clone().into()),
        Some(Constant::Undefined) => Val::Undefined,
        Some(Constant::Null) => Val::Null,
        Some(Constant::Boolean(value)) => Val::Bool(*value),
        _ => Val::Top,
    }
}

/// The kind of the int32 constant `number`: an int32 of that one value.
fn integer(number: f64) -> Val {
    Val::Int(IntRange::singleton(number as i32))
}

/// Whether `number` is an int32 (and not -0).
pub(super) fn is_int32(number: f64) -> bool {
    number == f64::from(number as i32) && !(number == 0.0 && number.is_sign_negative())
}

/// Applies `instruction` at `pc` to `state`: the value it returns from the function, or `None`
/// where control goes on.
pub(super) fn transfer(
    cx: &Context<'_>,
    pc: usize,
    (instruction, performed): (WideInstruction, Option<&Operation<u64, ()>>),
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Option<Val>, String> {
    let (instruction, returning) = instruction.split_return();
    if !returning && instruction.result_flags() != 0 {
        return Err(format!("{:?} with result flags", instruction.op()));
    }
    if let Some(()) = local(cx, instruction, state, out)? {
        return Ok(None);
    }
    for (register, kind) in super::dynamic::assumed(cx, instruction, state).into_iter().flatten() {
        state[register] = kind;
    }
    // A read of a field through another reference than `this` may read `this`'s: what the activation stored there is
    // published first (`heap::this_home`).
    if let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) =
        super::heap::field_lookup_if_role(instruction)
    {
        if super::heap::this_atom(instruction).is_none()
            && super::heap::this_home(cx, atom).is_some()
        {
            super::heap::publish(cx, state, &mut out.facts);
        }
    }
    // A named field write, a store's or a literal's definition (the catalog's field-write columns).
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        super::heap::store_field(cx, state, instruction, &mut out.facts)?;
        return Ok(None);
    }
    // A capture's read and store (the catalog's capture columns).
    if instruction.op().traits().has(Traits::CAPTURE_STORE) {
        super::heap::store_capture(cx, state, instruction, &mut out.facts)?;
        return Ok(None);
    }
    if instruction.op().traits().has(Traits::CAPTURE_LOAD) {
        let value = super::heap::capture(cx, pc, state, instruction, &mut out.facts)?;
        *state
            .get_mut(usize::from(instruction.result_register()))
            .ok_or("a result past the frame")? = value.clone();
        return Ok(returning.then_some(value));
    }
    // A branch on a register's truthiness: a boolean's byte, or a truthiness the kind decides (`Val::truth`).
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return match register(state, instruction.register_a())? {
            Val::Boolean | Val::StringProbe(_) | Val::Unset => Ok(None),
            kind if kind.truth().is_some() => Ok(None),
            // A word's truthiness is whether it is an address, not `null` (`closed`'s truthiness of a word).
            kind if kind.is_pointer() => Ok(None),
            // A number's is whether it is neither 0 nor NaN (an absent int32's NaN reads falsy, as `undefined` and `null` do).
            kind if kind.held_rank().is_some() => Ok(None),
            other => Err(format!("a branch on {other:?}")),
        };
    }
    let compare_jump = quench_runtime::staged::meaning_facts::is_compare_jump_operation(performed);
    // A constant array's elements are its program constants' kinds, joined as its definitions are (`heap::define_constants`).
    if let Some((_, quench_runtime::staged::Allocation::ConstArray { constant, count })) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    {
        super::heap::define_constants(cx, pc, (constant, count), &mut out.facts)?;
    }
    // RequireObjectCoercible guards its operand and writes no result (its result register is a real register, 0):
    // an operand proved present folds away (`Emitter::decided`); any other may be `null` or `undefined`, which declines.
    if quench_runtime::staged::meaning_facts::is_require_object_coercible_operation(performed) {
        return match register(state, instruction.register_b())? {
            Val::Unset => Ok(None),
            kind if present(&kind) => Ok(None),
            other => Err(format!("RequireObjectCoercible of {other:?}")),
        };
    }
    // An iteration of standard input's lines (`stdin_lines::transfer`).
    match super::stdin_lines::transfer(performed, instruction, state)? {
        Some(Some(value)) => {
            *state
                .get_mut(usize::from(instruction.result_register()))
                .ok_or("a result past the frame")? = value;
            return Ok(None);
        }
        Some(None) => return Ok(None),
        None => {}
    }
    super::heap::observe_identity(cx, state, (instruction, compare_jump), &mut out.facts)?;
    let value = match instruction.op() {
        _ if is_return_opcode(instruction) => {
            return Ok(Some(register(state, instruction.register_a())?));
        }
        // A throw leaves the instruction for its handler, or the function (`raised`): control does not go on.
        _ if quench_runtime::staged::meaning_facts::is_throw_operation(performed) => {
            return Ok(None)
        }
        _ if is_jump_opcode(instruction) => return Ok(None),
        // A branch table (a dense `switch`) picks its entry by its int32 selector (`ops::value`'s case slot).
        _ if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::BranchTable =>
        {
            return match register(state, instruction.register_a())? {
                Val::Unset => Ok(None),
                kind if kind.rank() == Some(RANK_INT32) => Ok(None),
                other => Err(format!("a branch table on {other:?}")),
            };
        }
        _ if compare_jump => {
            let operator = instruction.binary_operator_field();
            let (left, right) = (
                operand(cx, state, instruction.operand_b())?,
                operand(cx, state, instruction.operand_c())?,
            );
            if super::ops::decided(cx.facts, operator, &left, &right).is_none()
                && !super::ops::tested_by_value(cx.facts, operator, &left, &right)
            {
                super::ops::comparison(operator, &left, &right)?;
            }
            return Ok(None);
        }
        _ if is_define_array_element_opcode(instruction) => {
            super::heap::define_element(state, instruction, &mut out.facts)?;
            return Ok(None);
        }
        // An indexed store (the catalog's element-store column).
        _ if instruction.op().stores_element() => {
            super::heap::store_element(cx, (pc, state), rels, instruction, &mut out.facts)?;
            return Ok(None);
        }
        _ if is_forwarding_call_opcode(instruction) => {
            super::heap::called_out(cx, state, &mut out.facts);
            super::ops::forwarding_call(cx, state, pc, instruction, out)?
        }
        _ if is_call_opcode(instruction) => {
            super::heap::called_out(cx, state, &mut out.facts);
            super::stdin_lines::stepped(state, instruction);
            super::ops::call(cx, state, pc, instruction, out)?
        }
        _ if is_construct_opcode(instruction) => {
            super::heap::called_out(cx, state, &mut out.facts);
            super::heap::construct(cx, pc, state, instruction, (&mut out.calls, &mut out.facts))?
        }
        // A closure of a function whose maker keeps a record holds the record's address (`Facts::bound`).
        _ if is_make_closure_opcode(instruction) => {
            out.facts.parents[instruction.imm() as usize] = Some(cx.function);
            match cx.facts.records(cx.function) {
                true => Val::Bound(instruction.imm()),
                false => Val::Closure(instruction.imm()),
            }
        }
        _ if super::heap::object_literal(instruction).is_some() => {
            super::heap::define_literal(cx, pc, state, instruction, &mut out.facts)?
        }
        _ => {
            let value = super::ops::value(cx, (pc, performed), instruction, state, rels)?;
            match super::heap::this_atom(instruction) {
                Some(atom) => super::heap::forwarded(cx, state, atom, value),
                None => value,
            }
        }
    };
    // A returning instruction defines its result register too: a row's step writes it there, and the return reads it.
    // The write ends the bounds that held to the register's last value.
    unbind(state, usize::from(instruction.result_register()));
    *state
        .get_mut(usize::from(instruction.result_register()))
        .ok_or("a result past the frame")? = value.clone();
    Ok(returning.then_some(value))
}

/// Applies a store to a local slot or the opening of its temporal dead zone (the catalog's slot columns:
/// `Traits::STORES_LOCAL_SLOT`, `TDZ_INITIALIZE`) to `state`, whose slots past the registers are the frame's
/// locals: a store copies its register's kind into the slot (and into its result register where it has
/// one), and an environment local's store joins the kind into the environment its captures read. A slot in
/// its dead zone holds nothing (`Unset`): no read reaches it there (`bytecode::Initialized`, which the
/// emitter's rows take). `None` for any other instruction.
fn local(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<()>, String> {
    let traits = instruction.op().traits();
    let value = if traits.has(Traits::STORES_LOCAL_SLOT) {
        register(state, instruction.register_a())?
    } else if traits.has(Traits::TDZ_INITIALIZE) {
        Val::Unset
    } else {
        return Ok(None);
    };
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    if traits.has(Traits::ENV_LOCAL_ACCESS) {
        out.facts.store_env(cx.function, slot, &value);
    }
    if let Some(result) = traits
        .has(Traits::STORES_LOCAL_SLOT)
        .then(|| instruction.optional_register_b())
        .flatten()
    {
        unbind(state, usize::from(result));
        *state
            .get_mut(usize::from(result))
            .ok_or("a result past the frame")? = value.clone();
    }
    unbind(state, cx.registers + slot);
    *state
        .get_mut(cx.registers + slot)
        .ok_or("a local past the frame")? = value;
    Ok(Some(()))
}

/// Whether a value of this kind is never `null` or `undefined`: an object, an array, a string, a closure, a boolean or
/// a Number.
pub(super) fn present(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Object(_)
            | Val::Array(..)
            | Val::Arrays(_)
            | Val::Int(_)
            | Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::Text(_)
            | Val::Concat(_)
            | Val::Str
            | Val::Bytes
            | Val::Closure(_)
            | Val::Bound(_)
            | Val::Bool(_)
            | Val::Boolean
            | Val::Date
            | Val::Process
            | Val::Math
            | Val::Console
            | Val::Log
            | Val::LogBind
    )
}

/// The value of `register` in `state`, which must be defined.
pub(super) fn register(state: &[Val], register: u16) -> Result<Val, String> {
    match state.get(usize::from(register)) {
        Some(Val::Top) => Err(format!(
            "register {register} holds values of different kinds"
        )),
        Some(value) => Ok(value.clone()),
        None => Err("a register past the frame".into()),
    }
}

/// The handler that protects the instruction at `pc` of `function`: the innermost whose range holds it.
pub(super) fn handler(
    function: &quench_runtime::bytecode::Function,
    pc: usize,
) -> Option<&quench_runtime::bytecode::Handler> {
    function
        .handlers
        .iter()
        .filter(|handler| (handler.start as usize..handler.end as usize).contains(&pc))
        .min_by_key(|handler| handler.end - handler.start)
}

/// What the instruction at `pc` may raise in the kinds `state`: a throw its error (only an error record is thrown
/// here), a call what its callees' throws join (any error where the kinds do not name them), a field read or write of
/// an object that may be `null` the TypeError (`raising`); `None` where it raises nothing.
fn raised(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    (instruction, operation): (WideInstruction, Option<&Operation<u64, ()>>),
) -> Result<Option<Val>, String> {
    let instruction = instruction.split_return().0;
    // A trap restarts the run as the engine's: it raises nothing here.
    if super::ops::traps(cx, state, instruction) {
        return Ok(None);
    }
    if quench_runtime::staged::meaning_facts::is_throw_operation(operation) {
        return match register(state, instruction.register_a())? {
            Val::Failure => Ok(Some(Val::Failure)),
            Val::Unset => Ok(None),
            other => Err(format!("a throw of {other:?}")),
        };
    }
    // A fault in a function that catches it goes to its handler by an explicit test (`Emitter::own_fault`); any
    // other leaves for its caller's handlers (`unwind::from_fault`).
    if raises_unbound(instruction) || raising(cx, state, instruction) {
        return Ok(Some(Val::Failure));
    }
    match called(cx, state, pc, instruction) {
        None => Ok(Some(Val::Failure)),
        Some(functions) => {
            super::stdin_lines::admitted(cx, state, pc, instruction, &functions)?;
            let mut thrown = super::union::thrown_by(cx, &functions);
            // A union's class with no method: the call throws the TypeError of calling `undefined`.
            if super::union::not_callable(cx, state, pc, instruction) {
                thrown = thrown.join(&Val::Failure);
            }
            Ok((thrown != Val::Unset).then_some(thrown))
        }
    }
}
