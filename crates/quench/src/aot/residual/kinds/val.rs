//! The queries and the join of a `Val` (`Val::merged` decides which kind two paths' kinds meet at).
use super::*;

impl Val {
    /// Whether an object kind holds `undefined` apart from `null`, as its own word (`register_emit::UNDEFINED_WORD`):
    /// a maybe-null object or a union that joins `undefined`.
    pub(in crate::aot::residual) fn holds_undefined(&self) -> bool {
        matches!(
            self,
            Val::Nullish(_) | Val::Union(_, true) | Val::NullishStr
        )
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
            kind => *kind,
        }
    }

    /// Whether it is a Number or `undefined` (an `Optional` or a `NumberOptional`, which a growing array's holes join):
    /// what an element of an array may hold, numeric as `rank` reads it.
    pub(in crate::aot::residual) fn numeric_or_undefined(&self) -> bool {
        self.rank().is_some() || self.may_be_absent()
    }

    /// Whether it is `null` or `undefined`.
    pub(in crate::aot::residual) fn absent(&self) -> bool {
        matches!(self, Self::Null | Self::Undefined)
    }

    /// Whether a numeric kind may hold `undefined` or `null` (`Optional`, `NumberOptional`).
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

    /// Whether it is a method of a host prototype or namespace the build holds whole (`Math.floor`, a Number's
    /// `toFixed`, a string's `charAt`): a function no program writes.
    pub(in crate::aot::residual) fn host_method(&self) -> bool {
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
    pub(in crate::aot::residual) fn primitive_word(&self) -> bool {
        matches!(self, Self::Dynamic(classes, sites) if classes.get().is_empty() && sites.get().is_empty())
    }

    /// Whether it is an array: an array literal's, or one of several sites'.
    pub(in crate::aot::residual) fn is_array(&self) -> bool {
        matches!(self, Self::Array(..) | Self::Arrays(_))
    }

    /// Whether it is a run-time string value, which may be absent (`NullishStr`): a pointer to its length word.
    pub(in crate::aot::residual) fn string_value(&self) -> bool {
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
                | Self::LuaGlobals
                | Self::HostFunction(_)
        ) || self.host_method()
    }

    /// Its truthiness, where the kind decides it: `undefined` and `null` are falsy; a closure, an object and a host
    /// object truthy; a text by its length; an int32 by whether its range holds 0.
    pub(in crate::aot::residual) fn truth(&self) -> Option<bool> {
        match self {
            Self::Undefined | Self::Null => Some(false),
            Self::Bool(value) => Some(*value),
            kind if kind.always_truthy() => Some(true),
            Self::Text(text) => Some(!text.get().is_empty()),
            Self::Int(range) => int_truth(*range),
            Self::Real(low, high, _, nan) => real_truth(*low, *high, *nan),
            _ => None,
        }
    }

    /// Its truthiness under `rule`, where the kind decides it: ECMAScript's (`truth`), or Lua's, under which only
    /// `nil` (`undefined`, `null`) and `false` are falsy, so a kind ECMAScript's proves truthy, and any present kind
    /// but a boolean, is truthy.
    pub(in crate::aot::residual) fn truth_under(&self, rule: TruthRule) -> Option<bool> {
        match (rule, self) {
            (TruthRule::Coercive, kind) => kind.truth(),
            (_, Self::Undefined | Self::Null) => Some(false),
            (_, Self::Bool(value)) => Some(*value),
            (_, Self::Boolean) => None,
            (_, kind) => (kind.truth() == Some(true) || present(kind)).then_some(true),
        }
    }

    /// Whether the kind is truthy whatever it holds: an object, a closure, a host object or a host method.
    pub(in crate::aot::residual) fn always_truthy(&self) -> bool {
        self.host_method()
            || matches!(
                self,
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
                    | Self::Closures(_, false)
            )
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
            Self::Length(_) => Some(IntRange::NON_NEGATIVE),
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

    pub(in crate::aot::residual) fn join(&self, other: &Self) -> Self {
        self.merged(other, widened)
    }

    /// `join` at a loop's head (`head_widened`).
    pub(in crate::aot::residual) fn head_join(&self, other: &Self) -> Self {
        self.merged(other, head_widened)
    }

    /// The join of `self` and `other` with no bound rounded out (`IntRange::join`): where control arrives other than by
    /// a back edge, which `join` widens, so a range a comparison narrowed stays narrowed past the branch.
    pub(in crate::aot::residual) fn hull(&self, other: &Self) -> Self {
        self.merged(other, IntRange::join)
    }

    fn merged(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
            (Self::Unset, value) | (value, Self::Unset) => *value,
            (left, right) if left == right => *left,
            (left, right)
                if let Some(joined) = crate::aot::residual::dynamic::into_word(left, right) =>
            {
                joined
            }
            // Two int32 ranges meet no arm before their ranks' (`integers`).
            (Self::Int(_), Self::Int(_)) => integers(self, other, widen),
            _ => self.merged_optional(other, widen),
        }
    }

    /// The join of kinds one of which may be absent: an `Optional`, a `NumberOptional`, or `null`, `undefined` or an
    /// object of a class, joined with the other.
    fn merged_optional(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
            (left, right) if let Some(joined) = optional(left, right, widen) => joined,
            (left, right) if let Some(joined) = number_optional(left, right) => joined,
            // `undefined` joined into `null` or an object kind is a word 0 too, read only where it reads as `null` does.
            (left, right)
                if left.nullish() && right.nullish() && (left.undefined() || right.undefined()) =>
            {
                absent_objects(left, right)
            }
            (Self::Null, object) | (object, Self::Null) if object.class().is_some() => {
                Self::Ref(object.class().unwrap_or_default())
            }
            (left, right) if left.class().is_some() && left.class() == right.class() => {
                Self::Ref(left.class().unwrap_or_default())
            }
            _ => self.merged_functions(other, widen),
        }
    }

    /// The join of closures, methods and arrays: the kinds that name functions or array sites.
    fn merged_functions(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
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
                joined_arrays(left, right)
            }
            _ => self.merged_text(other, widen),
        }
    }

    /// The join of strings, booleans and indices below one length (the kinds a text or a bound names).
    fn merged_text(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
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
            _ => self.merged_numeric(other, widen),
        }
    }

    /// The join of numbers: int32 ranges, integers and binary64 intervals.
    fn merged_numeric(&self, other: &Self, widen: Widen) -> Self {
        match (self, other) {
            (left, right)
                if left.rank() == Some(RANK_INT32) && right.rank() == Some(RANK_INT32) =>
            {
                integers(left, right, widen)
            }
            (left, right) if let Some(joined) = integer_hull(left, right, widen) => joined,
            // Intervals join as their hull, each bound that grew widened as an int32's is (`reals::hull`).
            (left, right)
                if let Some(joined) = crate::aot::residual::reals::hull(left, right, widen) =>
            {
                joined
            }
            _ => joined_fallback(self, other),
        }
    }
}

/// The truthiness of an int32 range: falsy where it is 0, truthy where it excludes 0.
fn int_truth(range: IntRange) -> Option<bool> {
    if range.min == 0 && range.max == 0 {
        Some(false)
    } else if range.min > 0 || range.max < 0 {
        Some(true)
    } else {
        None
    }
}

/// The truthiness of a binary64 range: falsy where it holds only zeros (either sign) and NaN, truthy where it excludes
/// zero and NaN (`nan` says NaN is a member).
fn real_truth(low: f64, high: f64, nan: bool) -> Option<bool> {
    if low == 0.0 && high == 0.0 {
        Some(false)
    } else if !nan && (low > 0.0 || high < 0.0) {
        Some(true)
    } else {
        None
    }
}

/// The join of two array kinds: the one site of both, or the sorted sites of several (`Arrays`).
fn joined_arrays(left: &Val, right: &Val) -> Val {
    let mut sites = left.array_sites().unwrap_or_default();
    sites.extend(right.array_sites().unwrap_or_default());
    sites.sort_unstable();
    sites.dedup();
    match sites.as_slice() {
        [site] => Val::Array(site.0, site.1),
        _ => Val::Arrays(sites.into()),
    }
}

/// The join of two absent-capable object kinds (`null`, `undefined`, or an object of a class that may be absent): a
/// union of the classes where they differ, else a maybe-null object of the one class (or none).
fn absent_objects(left: &Val, right: &Val) -> Val {
    match (left.class(), right.class()) {
        (Some(a), Some(b)) if a != b => crate::aot::residual::union::nullable(&[a], &[b], true),
        (a, b) => Val::Nullish(a.or(b)),
    }
}

/// The join of kinds no arm above met: the union of objects of the classes both name, a rank's wider kind, a union
/// that may be `null` or `undefined` of objects of classes that differ, else what `dynamic` boxes the pair as.
fn joined_fallback(left: &Val, right: &Val) -> Val {
    match (left.objects(), right.objects(), left.rank(), right.rank()) {
        (Some(a), Some(b), ..) => crate::aot::residual::union::union(&a, &b),
        (_, _, Some(a), Some(b)) => Val::of_rank(a.max(b)),
        // Objects of classes that differ, where either may be absent: a union that may be `null` or `undefined`.
        _ => match (left.nullable_objects(), right.nullable_objects()) {
            (Some((a, x)), Some((b, y))) if !a.is_empty() || !b.is_empty() => {
                crate::aot::residual::union::nullable(&a, &b, x || y)
            }
            _ => crate::aot::residual::dynamic::joined(left, right).unwrap_or(Val::Top),
        },
    }
}
