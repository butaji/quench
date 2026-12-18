//! The language-neutral intrinsics a host maps its host functions onto.

/// Language-neutral runtime intrinsics that a `Host` may map specific host function indices onto
/// for direct VM execution without host-callback boxing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostIntrinsic {
    FloatSqrt,
    FloatSin,
    FloatCos,
    ExactFloor,
    ExactCeil,
    ExactAbs,
    ExactMin,
    ExactMax,
    ReturnMulti,
    /// Returns every argument (`ReturnMulti`) when the first is neither undefined, null nor
    /// `false` (Lua's `assert` passing); any other call is left to the host function.
    ReturnMultiIfFirstHolds,
    TakeExtraReturns,
    TakeFirstExtraReturn,
    /// The arguments of a call whose last argument is a call's values (Lua's `f(a, g())`): the
    /// leading arguments, then the last call's values, none where it returned none, as a fresh array.
    PackTrailingReturns,
    RawNext,
    SequenceConcatOneBased,
    SequenceAppendOneBased,
    /// `table.remove(t, pos)` of a plain one-based sequence: the element at `pos` is taken out
    /// and the run after it moves down in one memmove. Other shapes are the host's.
    SequenceRemoveOneBased,
    /// `table.unpack(t, i, j)` of a plain one-based sequence: its values as the call's returns.
    /// Other shapes, and ranges past the sequence, are the host's.
    SequenceUnpackOneBased,
    StringSliceOneBased,
    /// Lua's `math.fmod` over two numbers: the remainder of truncated division. A zero integer
    /// divisor is the host's error.
    FloatRemainderTruncated,
    /// Lua's `math.modf` over one number: the integral part and the fraction, as two returns.
    FloatSplit,
    /// `select('#', ...)`: the count of the arguments after the selector.
    RestCount,
    /// `select(n, ...)`: the arguments from position `n` on, a negative `n` counting back from the
    /// last. Any other selector, and a zero or out-of-range `n` below the first, is the host's.
    RestFrom,
    /// `len`, `byte`, `char` and `rep` have VM fast paths for flat ASCII text; the rest, and the
    /// `find`/`match`/`gmatch`/`gsub`/`format` calls, run their host function.
    StringLen,
    StringByte,
    StringChar,
    StringRep,
    StringFind,
    StringMatch,
    StringGmatch,
    StringGsub,
    StringFormat,
    /// Attaches a metatable to a table that has none (Lua's `setmetatable`); a protected or
    /// present metatable, or an argument of another type, is left to the host function.
    SetMetaDescriptor,
}

impl HostIntrinsic {
    /// Whether `Vm::host_intrinsic_value` handles the common fast path of this intrinsic.
    #[inline]
    pub const fn has_vm_fast_path(self) -> bool {
        !matches!(
            self,
            Self::PackTrailingReturns
                | Self::StringFind
                | Self::StringMatch
                | Self::StringGmatch
                | Self::StringGsub
                | Self::StringFormat
        )
    }
}

