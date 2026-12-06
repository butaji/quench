//! The support object's edge rows the lowering calls (`replay_support/edges.rs`): their ABI types
//! (`EDGES`, in declaration order) and the `Edge` each one is by index.

/// The ABI types an edge row takes: `P` a pointer.
#[derive(Clone, Copy)]
pub(in crate::aot::residual) enum T {
    /// A boolean byte.
    I8,
    I32,
    I64,
    F64,
    P,
}

/// The support object's edge rows the lowering may call, in declaration order (`Edge`).
pub(in crate::aot::residual) const EDGES: [(&str, &[T], &[T]); 36] = [
    ("quench_ignore_sigpipe", &[], &[]),
    ("quench_argument_count", &[], &[T::I32]),
    ("quench_argument", &[T::F64, T::P, T::P, T::P], &[T::P]),
    ("quench_string_number", &[T::P, T::P], &[T::F64]),
    ("quench_line_text", &[T::P, T::P], &[]),
    ("quench_line_integer", &[T::I64], &[]),
    ("quench_line_space", &[], &[]),
    ("quench_line_end", &[], &[]),
    ("quench_arena_allocate", &[T::P], &[T::P]),
    ("quench_arena_bump", &[T::P, T::P], &[T::P]),
    ("quench_region_allocate", &[T::P], &[T::P]),
    ("quench_arena_mark", &[], &[T::P]),
    ("quench_arena_release", &[T::P], &[]),
    ("quench_array_push", &[T::P, T::I64], &[T::I32]),
    ("quench_array_push_number", &[T::P, T::F64], &[T::I32]),
    ("quench_time_value", &[], &[T::F64]),
    ("quench_math_log", &[T::F64], &[T::F64]),
    ("quench_math_pow", &[T::F64, T::F64], &[T::F64]),
    ("quench_number_remainder", &[T::F64, T::F64], &[T::F64]),
    ("quench_number_fixed", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_number_precision", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_number_radix", &[T::F64, T::I32, T::P], &[T::P]),
    ("quench_sites", &[T::P, T::P], &[]),
    ("quench_throw", &[T::P], &[]),
    ("quench_text_begin", &[], &[]),
    ("quench_text_bytes", &[T::P, T::P], &[]),
    ("quench_text_integer", &[T::I64], &[]),
    ("quench_text_end", &[T::P], &[T::P]),
    ("quench_line_number", &[T::F64], &[]),
    ("quench_text_number", &[T::F64], &[]),
    ("quench_text_string", &[], &[T::P]),
    ("quench_array_pop", &[T::P, T::I64], &[T::I64]),
    ("quench_array_reserve", &[T::P, T::I64, T::I64], &[]),
    ("quench_input_line", &[], &[T::P, T::I64]),
    ("quench_input_read", &[T::P, T::I64], &[T::I64]),
    (
        "quench_input_line_end",
        &[T::P, T::I64, T::I64, T::P, T::P],
        &[T::I32],
    ),
];

/// An edge row by its index in `EDGES`.
#[derive(Clone, Copy)]
pub(in crate::aot::residual) enum Edge {
    IgnoreSigpipe,
    ArgumentCount,
    Argument,
    StringNumber,
    LineText,
    LineInteger,
    LineSpace,
    LineEnd,
    ArenaAllocate,
    /// A new object's memory where neither arena must grow, else null (`arena::quench_arena_bump`): never collects.
    ArenaBump,
    /// A new object's memory in the open region of a function whose objects die when it returns
    /// (`arena::quench_region_allocate`): never null, never collects.
    RegionAllocate,
    ArenaMark,
    ArenaRelease,
    ArrayPush,
    ArrayPushNumber,
    TimeValue,
    MathLog,
    MathPow,
    NumberRemainder,
    NumberFixed,
    NumberPrecision,
    NumberRadix,
    /// Registers the site table (`unwind::register`) and the collector's roots: the entry's frame and the root table.
    Sites,
    /// Throws an error record (`unwind::throw`): it returns to a handler, never to its call.
    Throw,
    /// An error's message, built as a line is (`edges::quench_text_*`).
    TextBegin,
    TextBytes,
    TextInteger,
    TextEnd,
    /// `Number::toString` of a binary64, appended to the line or the message.
    LineNumber,
    TextNumber,
    /// Ends the text as a string value (`kinds::Val::Str`).
    TextString,
    /// Removes a growing array's last value (`Array.prototype.pop`).
    ArrayPop,
    /// Grows a growing array to hold a store at a key past its length (an indexed store's edge).
    ArrayReserve,
    /// Standard input's next line: its UTF-16 units' address (null past the last) and count (`input::quench_input_line`).
    InputLine,
}

impl Edge {
    /// Whether the edge row may collect (`replay_support::collector`): it makes a new object, so a call of it is a
    /// safepoint. A row that only grows a buffer (an array's values, a message's text) allocates without collecting:
    /// what growth leaves behind is at most what the buffer holds, and the next new object collects it.
    pub(in crate::aot::residual) const fn collects(self) -> bool {
        matches!(
            self,
            Edge::ArenaAllocate
                | Edge::NumberFixed
                | Edge::NumberPrecision
                | Edge::NumberRadix
                | Edge::TextString
        )
    }
}
