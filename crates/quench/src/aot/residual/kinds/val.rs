//! The queries a kind answers: its rank, its integer or Number range, its truth, its class and its closures, which
//! `join` and the solver read.
use super::*;

impl Val {
    /// Whether an object kind holds `undefined` apart from `null`, as its own word (`register_emit::UNDEFINED_WORD`):
    /// a maybe-null object or a union that joins `undefined`.
    pub(in crate::aot::residual) fn holds_undefined(&self) -> bool {
        matches!(self, Val::Nullish(_) | Val::Union(_, true))
    }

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

    /// Whether a numeric kind may hold `undefined` or `null` (an `Optional` or a `NumberOptional`).
    pub(in crate::aot::residual) fn may_be_absent(&self) -> bool {
        matches!(self, Self::Optional(..) | Self::NumberOptional(_))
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

    /// Whether it borrows the input's current line (`stdin_lines::stepped`).
    pub(in crate::aot::residual) fn borrowed(&self) -> bool {
        match self {
            Self::LinePromise | Self::LineStep | Self::Line => true,
            Self::Length(bound) | Self::Below(bound, _) => {
                bound.site == crate::aot::residual::stdin_lines::LINE_SITE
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
                | Self::CharAt
                | Self::Substr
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
            | Self::CharAt
            | Self::Substr
            | Self::Date
            | Self::Failure
            | Self::Console
            | Self::Log
            | Self::LogBind
            | Self::Argv
            | Self::Closures(_, false) => Some(true),
            Self::Text(text) => Some(!text.get().is_empty()),
            Self::Int(range) if range.min == 0 && range.max == 0 => Some(false),
            Self::Int(range) if range.min > 0 || range.max < 0 => Some(true),
            _ => None,
        }
    }

    /// Whether it is `null`, `undefined`, or an object of one class that may be either (`Nullish`).
    pub(in crate::aot::residual) fn nullish(&self) -> bool {
        matches!(self, Self::Null | Self::Undefined | Self::Nullish(_)) || self.class().is_some()
    }

    /// Whether it may be `undefined` among objects (`Nullish`).
    pub(in crate::aot::residual) fn undefined(&self) -> bool {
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
            Self::Arrays(sites) => Some(sites.get().to_vec()),
            _ => None,
        }
    }

    pub(in crate::aot::residual) fn objects(&self) -> Option<Ids> {
        match self {
            Self::Object(class) => Some(Ids::One([*class])),
            Self::Union(classes, false) => Some(Ids::Held(classes.get())),
            _ => None,
        }
    }

    /// The classes an object kind may be of, and whether it may also be `null` or `undefined`: `null`, `undefined`
    /// and a maybe-absent object's absence are of none.
    pub(in crate::aot::residual) fn nullable_objects(&self) -> Option<(Ids, bool)> {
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
    pub(in crate::aot::residual) fn closures(&self) -> Option<(Ids, bool)> {
        match self {
            Self::Closure(function) | Self::Bound(function) => Some((Ids::One([*function]), false)),
            Self::Closures(functions, absent) => Some((Ids::Held(functions.get()), *absent)),
            Self::Null | Self::Undefined | Self::Nullish(None) => Some((Ids::Empty, true)),
            _ => None,
        }
    }
}
