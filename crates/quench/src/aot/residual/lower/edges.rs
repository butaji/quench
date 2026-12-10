//! The edge rows the residual calls (`EDGES`, in the support object's declaration order), and the `Edge` index each
//! call names them by. The rows' ABI types are the lowering's own; a call of one is `Emitter::edge_call`.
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
pub(in crate::aot::residual) const EDGES: [(&str, &[T], &[T]); 45] = [
    ("quench_ignore_sigpipe", &[], &[]),
    ("quench_argument_count", &[], &[T::I32]),
    ("quench_argument", &[T::F64, T::P, T::P, T::P], &[T::P]),
    ("quench_string_number", &[T::P, T::P], &[T::F64]),
    ("quench_line_text", &[T::P, T::P], &[]),
    ("quench_line_integer", &[T::I64], &[]),
    ("quench_line_space", &[], &[]),
    ("quench_line_end", &[], &[]),
    ("quench_arena_allocate", &[T::P], &[T::P]),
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
    ("quench_array_reserve", &[T::P, T::I64, T::I64, T::I64], &[]),
    ("quench_input_line", &[], &[T::P, T::I64]),
    ("quench_withhold", &[], &[]),
    ("quench_restart", &[T::I64], &[]),
    ("quench_strings_equal", &[T::P, T::P], &[T::I8]),
    (
        "quench_regexp_find",
        &[T::I64, T::P, T::P, T::P, T::I32],
        &[T::I32],
    ),
    (
        "quench_regexp_replace",
        &[T::I64, T::P, T::P, T::P, T::P],
        &[T::I32],
    ),
    ("quench_regexp_reset", &[T::I64], &[]),
    ("quench_text_substring", &[T::P, T::I32, T::I32], &[T::I8]),
    ("quench_string_units", &[T::P], &[T::I32]),
    ("quench_string_unit", &[T::P, T::I32], &[T::I32]),
    ("quench_arena_allocate_preserving", &[T::P], &[T::P]),
    ("quench_strings_order", &[T::P, T::P], &[T::I32]),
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
    /// Grows a growing array to hold a store at a key past its length (an indexed store's edge).
    ArrayReserve,
    /// Standard input's next line: its UTF-16 units' address (null past the last) and count (`input::quench_input_line`).
    InputLine,
    /// Withholds the image's output until it ends (`fallback::quench_withhold`): the entry's first call where the image
    /// checks a fact its analysis assumed.
    Withhold,
    /// Starts the process again as the engine's run (`fallback::quench_restart`): an assumed fact failed its check.
    /// It never returns.
    Restart,
    /// Whether two string values are equal (`text::quench_strings_equal`), as a byte.
    StringsEqual,
    /// A literal's matcher run over an ASCII subject (`regexp_edges::quench_regexp_find`): a `regexp` status.
    RegExpFind,
    /// A literal's `replace` of an ASCII subject into the text (`regexp_edges::quench_regexp_replace`).
    RegExpReplace,
    /// A literal's evaluation: a new object of its site, whose `lastIndex` is 0 (`regexp_edges::quench_regexp_reset`).
    RegExpReset,
    /// `substring` of a string value written into the text, as a byte: whether it served the string
    /// (`string_slice_edges::quench_text_substring`).
    TextSubstring,
    /// The UTF-16 unit count of a string past ASCII (`string_slice_edges::quench_string_units`).
    StringUnits,
    /// The UTF-16 unit of a string past ASCII at an index, or `NO_UNIT` (`string_slice_edges::quench_string_unit`).
    StringUnit,
    /// `ArenaAllocate` keeping every register but its result (`preserving::PRESERVING`), where a float outlives it.
    ArenaAllocatePreserving,
    /// The order of two string values by their UTF-16 units (`text::quench_strings_order`): -1, 0 or 1.
    StringsOrder,
}

impl Edge {
    /// Whether a call of the edge row comes back: `Restart` starts the process again as the engine's run, so nothing
    /// past its call reads what the call may have changed (`Emitter::edge_call`).
    pub(in crate::aot::residual) const fn returns(self) -> bool {
        !matches!(self, Edge::Restart)
    }
}
