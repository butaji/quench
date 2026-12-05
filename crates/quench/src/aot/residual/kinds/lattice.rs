//! The register kinds (`Val`) and their accessors: what each kind holds, its rank, and what its consumers read.
use super::*;

/// A register's value at one instruction, ordered by `join`.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::aot::residual) enum Val {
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
    /// comparison's edge (`super::super::reals::narrow`).
    Real(f64, f64, bool, bool),
    /// A binary64 Number that is an integer in this range, within `IntRange::EXACT` (so every integer of it is exact):
    /// the sum, difference or product of integers whose exact result stays there (`super::super::ops::number`), an index past int32.
    /// Integral already, its element read tests the key by one conversion and the length's unsigned compare
    /// (`closed_code::integer_index`), with no integrality test.
    Integer(IntRange),
    Text(Rc<str>),
    Closure(u32),
    Process,
    /// The intrinsic `Math` the global `Math` names: a binding the closed program never writes (a global write is
    /// outside its forms), so the edge proves it once, at init. The fields the program stores on it are its own
    /// (`super::super::heap::Facts::statics`, as a closure's).
    Math,
    /// The function `Native` of the intrinsic `Math`, one no store replaced: an edge row of Numbers
    /// (`super::super::ops::math_edge`), a Static value the build holds whole.
    MathFunction(Native),
    /// A builtin of the global object (`builtins::global`), answered from its argument kinds (`builtins::call`).
    Builtin(Native),
    /// An intrinsic constructor a global name binds (`super::super::ops::INTRINSICS`), a binding the closed program never writes
    /// (as `Math`'s).
    Constructor(Intrinsic),
    /// A Date object `new Date()` built: its time value, which the clock edge read once (`lower::Edge::TimeValue`),
    /// a binary64. A Date is never written here, so the value is the object's whole state; ToPrimitive with hint
    /// number reads it (`super::super::ops::numeric`).
    Date,
    Console,
    Log,
    Argv,
    /// An element of `process.argv`: its bytes, or `undefined` past its end.
    Argument,
    /// A string an edge row wrote (a Number's `toFixed` text): its bytes' address and length.
    Bytes,
    /// Method `NUMBER_METHODS[i]` of `Number.prototype`, read from a Number, a Static value: its call formats the
    /// receiver through an edge row (`super::super::ops::NUMBER_METHODS`).
    NumberMethod(u8),
    /// `charCodeAt` read from a string, a Static method of `String.prototype` (no program writes the intrinsic
    /// prototype): its call of a text the build holds at an index it holds is the code unit, Static (`super::super::ops::call`).
    CharCodeAt,
    /// A string built of texts and values captured where it was built.
    Concat(Rc<[Piece]>),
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
    /// An operator that reads `undefined` as NaN (an arithmetic or relational one, `super::super::ops::numeric`) reads it as the
    /// Number it holds where it cannot be `null`, and a relation that holds proves it the int32
    /// (`super::super::ops::bounded`); any operator that tells `undefined` from `null` or from NaN (an equality, `typeof`, a
    /// print, `+`) declines.
    Optional(IntRange, bool),
    /// A binary64 Number, or `undefined` (a hole, NaN as `Optional`'s is), also `null` where the flag says so: what a
    /// growing array's elements join where a Number is stored past its holes. Operators read it as `Optional` does
    /// (`super::super::ops::numeric`); any that tells `undefined` from NaN or from `null` declines, as for `Optional`.
    NumberOptional(bool),
    /// A class's prototype (`C.prototype`), known whole: what its fields hold are the class's
    /// methods, Static facts of the closed program (`super::super::heap::Facts::methods`).
    Prototype(u32),
    /// A boolean, a comparison's result: a byte, 0 or 1.
    Boolean,
    /// An array literal built at (function, pc): a pointer to its fixed count of words
    /// (`super::super::heap::Facts::arrays`).
    Array(u32, u32),
    /// Growing arrays of two or more sites (sorted) that reach one place: a pointer to one of their records. Their
    /// records share one layout (`super::super::heap::GROWN_WORDS`), and their values are one join, which `super::super::union::link_arrays` keeps
    /// the same at every member, so an element read or store through the union is one place of one representation.
    Arrays(Rc<[(u32, u32)]>),
    /// The int32 residue (modulo 2^32) of an integer in this range (within `IntRange::EXACT`, so its
    /// binary64 is exact): an integer operation whose every use applies ToInt32 (`aot_facts::truncated`),
    /// computed wrapping. No other instruction reads it.
    Wrapped(IntRange),
    /// An object of one of two or more classes (sorted): a pointer whose object's first word is its class
    /// (`super::super::union::tagged`). Where the flag says so it may also be `null` or `undefined`, the words 0 and
    /// `register_emit::UNDEFINED_WORD` on the first page: only what reads them alike reads it (a field or a method,
    /// whose fault is the TypeError; truthiness; a loose test against `null`; a copy), as for `Nullish`.
    Union(Rc<[u32]>, bool),
    /// Method `atom` read from a `Union`: the closure is the receiver's class's, which the call
    /// picks by the class word (`super::super::union::targets`).
    Method(u32),
    /// `call` of `Function.prototype` read from closure `f`, a Static method no program writes: its call is `f`'s,
    /// with its first argument as `this` (`super::super::ops::call`).
    Invoke(u32),
    /// `apply` of `Function.prototype` read from closure `f`: a forwarding call (`f.apply(t, arguments)`) is `f`'s,
    /// with `t` as `this` and the caller's arguments as its own (`super::super::ops::forwarding_call`).
    Apply(u32),
    /// The length of an array of the literal at `Bound::site` when it was read, from the frame slot `Bound::holder`:
    /// an int32 at least 0. Arrays only grow (a residual array is never shortened), so an index below it stays below
    /// that array's length.
    Length(Bound),
    /// An int32 in this range, at least 0 and below a `Length` of the array `Bound` names: an index the build proved
    /// in bounds at the comparison that bounded it (`super::super::ops::bounded`), so a read of that array at it needs no test.
    Below(Bound, IntRange),
    /// `push` of the array literal at (function, pc), a Static method: its call appends to the array, whose words
    /// then grow (`super::super::heap::Facts::grown`).
    Push((u32, u32)),
    /// `pop` of the array literal at (function, pc), a Static method: its call removes the array's last value and
    /// answers it, or `undefined` where it holds none (`super::super::heap::Facts::popped`).
    Pop((u32, u32)),
    /// `join` of the array literal at (function, pc), a Static method: its call writes the array's strings, the
    /// separator between them, as one string (`Emitter::join`).
    Join((u32, u32)),
    /// A closure of function `f` whose maker keeps its environment in a record (`super::super::heap::Facts::bound`): a pointer
    /// to that record, which its calls pass and its captures read through.
    Bound(u32),
    /// One of two or more closures (sorted functions), or of one closure or `null` where the flag says it may be
    /// `null`: a word holding the closure's record address (0 for one with none) tagged in its low bits with the
    /// function's tag (`Analysis::closure_tag`), or 0 for `null`. A call picks its function by the tag.
    Closures(Rc<[u32]>, bool),
    /// A boolean the build knows: a test its operand's kind decides (`typeof` of a value the build holds whole).
    Bool(bool),
    /// A string the build does not hold whole (paths that disagree on which text it is): a pointer to its length word,
    /// then its bytes (`closed_code::string_bytes`). A text the build holds conforms to it as its constant in the
    /// image's data; a value it builds, as the text the support object's text rows write (`Edge::TextString`).
    Str,
    /// A Number a non-writable, non-configurable global names (`super::super::ops::FROZEN_NUMBERS`): `Infinity`, `NaN`.
    Frozen(u8),
    /// Export `super::super::stdin_lines::EXPORTS[i]` of a built-in module, which an import binding names.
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
    /// line, and their count. All three borrow the input until the next call of `next` (`super::super::stdin_lines::stepped`).
    LinePromise,
    LineStep,
    Line,
    /// Paths disagree on what it is: reading it ends the residual program.
    Top,
}

/// The intrinsic constructors the residual builds with: `new Date()` a time value, `new Array()` and `new Object()`
/// an empty array or object of the construction's site, as the literals `[]` and `{}` are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) enum Intrinsic {
    Date,
    Array,
    Object,
    /// `Error`, `TypeError` and `RangeError`: an error record of the class `unwind::ERROR_NAMES` names.
    Error,
    TypeError,
    RangeError,
    /// `String(value)`: the value's text, as a concatenation holds its part (`super::super::ops::call`).
    String,
}

/// A part of a `Concat`: a text, or the value operand `side` of the `+` at `pc` held there.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::aot::residual) enum Piece {
    Text(Rc<str>),
    Value { pc: u32, side: u8, kind: Val },
}

/// The rank of an int32 kind: the narrowest numeric kind.
pub(in crate::aot::residual) const RANK_INT32: u8 = 0;
/// Any int32.
pub(in crate::aot::residual) const INT32: Val = Val::Int(IntRange::FULL);
/// The rank of an int32-or-absent kind (`Val::Optional`): a word holding the int32 sign-extended, or
/// `closed_code::ABSENT_INT32` for `undefined` and `null`.
pub(in crate::aot::residual) const RANK_OPTIONAL: u8 = 1;
/// The rank of a Number kind: the widest numeric kind, a binary64.
pub(in crate::aot::residual) const RANK_NUMBER: u8 = 2;
/// The rank a comparison of addresses compares at: past every numeric kind.
pub(in crate::aot::residual) const RANK_POINTER: u8 = 3;

impl Val {
    /// The numeric kinds, in widening order.
    pub(in crate::aot::residual) fn rank(&self) -> Option<u8> {
        match self {
            Self::Int(_) | Self::Wrapped(_) | Self::Length(_) | Self::Below(..) => Some(RANK_INT32),
            Self::Number | Self::Real(..) | Self::Integer(_) => Some(RANK_NUMBER),
            _ => None,
        }
    }

    /// The integers a kind holds as a value: an int32's range or an `Integer`'s (`None` for a kind that is no integer
    /// value; a `Wrapped` residue is not one).
    pub(in crate::aot::residual) fn integer(&self) -> Option<IntRange> {
        match self {
            Self::Integer(range) => Some(*range),
            Self::Int(_) | Self::Below(..) | Self::Length(_) => self.range(),
            _ => None,
        }
    }

    /// A Number known to lie in `low..=high` (`Val::Real`), with `-0` among its members where `negative_zero` says;
    /// the caller orders the bounds (`total_min`, `total_max`).
    pub(in crate::aot::residual) fn real(low: f64, high: f64, negative_zero: bool) -> Self {
        Self::Real(low, high, negative_zero, false)
    }

    /// The kind a word that crosses a function or a field holds a value of this kind as: a concatenation as the string
    /// value it makes (`Emitter::conform`), whose pieces are captures of one function's frame; any other kind as itself.
    pub(in crate::aot::residual) fn as_word(&self) -> Val {
        match self {
            Self::Concat(_) => Self::Str,
            kind => kind.clone(),
        }
    }

    /// Whether it is a Number or `undefined` (an `Optional` or a `NumberOptional`, which a growing array's holes join):
    /// what an element of an array may hold, numeric as `rank` reads it.
    pub(in crate::aot::residual) fn numeric_or_undefined(&self) -> bool {
        self.rank().is_some() || self.may_be_absent()
    }

    /// Whether it is a numeric kind that may hold `undefined` or `null` (`Optional`, `NumberOptional`).
    pub(in crate::aot::residual) fn may_be_absent(&self) -> bool {
        matches!(self, Self::Optional(..) | Self::NumberOptional(_))
    }

    /// Whether it is an object kind that may also be `undefined` (`Nullish`, a nullable `Union`).
    pub(in crate::aot::residual) fn objects_or_undefined(&self) -> bool {
        matches!(self, Self::Nullish(_) | Self::Union(_, true))
    }

    /// The rank of the word a value of this kind is held in: a numeric kind's own, and a Date's time value's (a
    /// binary64). Where the value's JS type matters (an operator, a join, a string piece) `rank` is the one read.
    pub(in crate::aot::residual) fn held_rank(&self) -> Option<u8> {
        match self {
            Self::Optional(..) => Some(RANK_OPTIONAL),
            Self::Date | Self::NumberOptional(_) => Some(RANK_NUMBER),
            kind => kind.rank(),
        }
    }

    /// Whether the image holds it as a string's bytes and length (`Held::Bytes`): an argument, or an edge row's text.
    pub(in crate::aot::residual) fn held_bytes(&self) -> bool {
        matches!(self, Self::Argument | Self::Bytes)
    }

    /// Whether the image holds it in two words (`Held::Bytes`): a string's bytes and length, or a line's units and
    /// count (`Val::Line`).
    pub(in crate::aot::residual) fn held_pair(&self) -> bool {
        self.held_bytes() || matches!(self, Self::LinePromise | Self::LineStep | Self::Line)
    }

    /// Whether it borrows the input's current line (`super::super::stdin_lines::stepped`).
    pub(in crate::aot::residual) fn borrowed(&self) -> bool {
        match self {
            Self::LinePromise | Self::LineStep | Self::Line => true,
            Self::Length(bound) | Self::Below(bound, _) => {
                bound.site == super::super::stdin_lines::LINE_SITE
            }
            _ => false,
        }
    }

    pub(in crate::aot::residual) fn of_rank(rank: u8) -> Self {
        if rank == RANK_INT32 {
            INT32
        } else {
            Self::Number
        }
    }

    /// Whether it is a string that is never `undefined` (an argument may be): one a join with another holds as its
    /// pointer (`Str`).
    pub(in crate::aot::residual) fn string(&self) -> bool {
        matches!(
            self,
            Self::Text(_) | Self::Concat(_) | Self::Bytes | Self::Str
        )
    }

    /// Whether the code holds it as a pointer: an object, or `null`.
    pub(in crate::aot::residual) fn is_pointer(&self) -> bool {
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
        )
    }

    /// Whether it is one value the build holds whole (a Static fact of the closed program): a word that holds it
    /// stores and reads nothing, so its stores and reads fold.
    pub(in crate::aot::residual) fn whole(&self) -> bool {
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
                | Self::MathFunction(_)
                | Self::Builtin(_)
                | Self::NumberMethod(_)
                | Self::CharCodeAt
                | Self::Console
                | Self::Log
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
        )
    }

    /// Its truthiness, where the kind decides it: `undefined` and `null` are falsy; a closure, an object and a host
    /// object truthy; a text by its length; an int32 by whether its range holds 0.
    pub(in crate::aot::residual) fn truth(&self) -> Option<bool> {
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
            | Self::MathFunction(_)
            | Self::Builtin(_)
            | Self::NumberMethod(_)
            | Self::CharCodeAt
            | Self::Date
            | Self::Failure
            | Self::Console
            | Self::Log
            | Self::Argv
            | Self::Closures(_, false) => Some(true),
            Self::Text(text) => Some(!text.is_empty()),
            Self::Int(range) if range.min == 0 && range.max == 0 => Some(false),
            Self::Int(range) if range.min > 0 || range.max < 0 => Some(true),
            _ => None,
        }
    }

    /// Whether it is `null`, `undefined`, or an object of one class that may be either (`Nullish`).
    pub(super) fn nullish(&self) -> bool {
        matches!(self, Self::Null | Self::Undefined | Self::Nullish(_)) || self.class().is_some()
    }

    /// Whether it may be `undefined` among objects (`Nullish`).
    pub(super) fn undefined(&self) -> bool {
        matches!(self, Self::Undefined | Self::Nullish(_))
    }

    /// The class of an object kind.
    pub(in crate::aot::residual) fn class(&self) -> Option<u32> {
        match self {
            Self::Object(class) | Self::Ref(class) | Self::Nullish(Some(class)) => Some(*class),
            _ => None,
        }
    }

    /// The integers an integer kind may be.
    pub(in crate::aot::residual) fn range(&self) -> Option<IntRange> {
        match self {
            Self::Int(range) | Self::Wrapped(range) | Self::Below(_, range) => Some(*range),
            Self::Length(_) => IntRange::bounds(0, IntRange::FULL.max),
            _ => None,
        }
    }

    /// The classes a non-null object kind may be of.
    /// The sites of the growing or literal arrays a kind may be.
    pub(in crate::aot::residual) fn array_sites(&self) -> Option<Vec<(u32, u32)>> {
        match self {
            Self::Array(function, pc) => Some(vec![(*function, *pc)]),
            Self::Arrays(sites) => Some(sites.to_vec()),
            _ => None,
        }
    }

    pub(in crate::aot::residual) fn objects(&self) -> Option<&[u32]> {
        match self {
            Self::Object(class) => Some(std::slice::from_ref(class)),
            Self::Union(classes, false) => Some(classes),
            _ => None,
        }
    }

    /// The classes an object kind may be of, and whether it may also be `null` or `undefined`: `null`, `undefined`
    /// and a maybe-absent object's absence are of none.
    pub(in crate::aot::residual) fn nullable_objects(&self) -> Option<(&[u32], bool)> {
        match self {
            Self::Object(class) => Some((std::slice::from_ref(class), false)),
            Self::Ref(class) | Self::Nullish(Some(class)) => {
                Some((std::slice::from_ref(class), true))
            }
            Self::Union(classes, nullable) => Some((classes, *nullable)),
            Self::Null | Self::Undefined | Self::Nullish(None) => Some((&[], true)),
            _ => None,
        }
    }

    /// The functions a closure kind may be, and whether it may be absent: `null` or `undefined` itself is none, and
    /// is absent (a closure set's word 0 holds either, as `nullable_objects` reads both alike).
    pub(in crate::aot::residual) fn closures(&self) -> Option<(&[u32], bool)> {
        match self {
            Self::Closure(function) | Self::Bound(function) => {
                Some((std::slice::from_ref(function), false))
            }
            Self::Closures(functions, absent) => Some((functions, *absent)),
            Self::Null | Self::Undefined | Self::Nullish(None) => Some((&[], true)),
            _ => None,
        }
    }
}
