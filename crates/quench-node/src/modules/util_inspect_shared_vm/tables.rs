//! The inspect tables: `inspectDefaultOptions`, `inspect.colors` and `inspect.styles`, the
//! built-in constructor names `%s` inspects instead of converting, and the primordials the
//! formatter captures.

use crate::modules::console_format_shared_vm::{DEFAULT_DEPTH, DEFAULT_MAX_ARRAY_LENGTH};

/// `inspectDefaultOptions.maxStringLength`.
pub(super) const DEFAULT_MAX_STRING_LENGTH: f64 = 10_000.0;
/// `inspectDefaultOptions.breakLength`.
pub(super) const DEFAULT_BREAK_LENGTH: f64 = 80.0;
/// `inspectDefaultOptions.compact`: how many innermost levels share a line.
pub(super) const DEFAULT_COMPACT_LEVELS: f64 = 3.0;

/// `inspectDefaultOptions`, in Node's order.
pub(crate) const DEFAULT_OPTIONS: [(&str, DefaultOption); 12] = [
    ("showHidden", DefaultOption::Boolean(false)),
    ("depth", DefaultOption::Number(DEFAULT_DEPTH)),
    ("colors", DefaultOption::Boolean(false)),
    ("customInspect", DefaultOption::Boolean(true)),
    ("showProxy", DefaultOption::Boolean(false)),
    (
        "maxArrayLength",
        DefaultOption::Number(DEFAULT_MAX_ARRAY_LENGTH as f64),
    ),
    (
        "maxStringLength",
        DefaultOption::Number(DEFAULT_MAX_STRING_LENGTH),
    ),
    ("breakLength", DefaultOption::Number(DEFAULT_BREAK_LENGTH)),
    ("compact", DefaultOption::Number(DEFAULT_COMPACT_LEVELS)),
    ("sorted", DefaultOption::Boolean(false)),
    ("getters", DefaultOption::Boolean(false)),
    ("numericSeparator", DefaultOption::Boolean(false)),
];

#[derive(Clone, Copy)]
pub(crate) enum DefaultOption {
    Boolean(bool),
    Number(f64),
}

/// The SGR foreground and background resets the color table closes with.
const DEFAULT_FOREGROUND: u8 = 39;
const DEFAULT_BACKGROUND: u8 = 49;
/// `inspect.colors`: each name's SGR open and close codes.
pub(crate) const COLORS: &[(&str, u8, u8)] = &[
    ("reset", 0, 0),
    ("bold", 1, 22),
    ("dim", 2, 22),
    ("italic", 3, 23),
    ("underline", 4, 24),
    ("blink", 5, 25),
    ("inverse", 7, 27),
    ("hidden", 8, 28),
    ("strikethrough", 9, 29),
    ("doubleunderline", 21, 24),
    ("black", 30, DEFAULT_FOREGROUND),
    ("red", 31, DEFAULT_FOREGROUND),
    ("green", 32, DEFAULT_FOREGROUND),
    ("yellow", 33, DEFAULT_FOREGROUND),
    ("blue", 34, DEFAULT_FOREGROUND),
    ("magenta", 35, DEFAULT_FOREGROUND),
    ("cyan", 36, DEFAULT_FOREGROUND),
    ("white", 37, DEFAULT_FOREGROUND),
    ("bgBlack", 40, DEFAULT_BACKGROUND),
    ("bgRed", 41, DEFAULT_BACKGROUND),
    ("bgGreen", 42, DEFAULT_BACKGROUND),
    ("bgYellow", 43, DEFAULT_BACKGROUND),
    ("bgBlue", 44, DEFAULT_BACKGROUND),
    ("bgMagenta", 45, DEFAULT_BACKGROUND),
    ("bgCyan", 46, DEFAULT_BACKGROUND),
    ("bgWhite", 47, DEFAULT_BACKGROUND),
    ("framed", 51, 54),
    ("overlined", 53, 55),
    ("gray", 90, DEFAULT_FOREGROUND),
    ("redBright", 91, DEFAULT_FOREGROUND),
    ("greenBright", 92, DEFAULT_FOREGROUND),
    ("yellowBright", 93, DEFAULT_FOREGROUND),
    ("blueBright", 94, DEFAULT_FOREGROUND),
    ("magentaBright", 95, DEFAULT_FOREGROUND),
    ("cyanBright", 96, DEFAULT_FOREGROUND),
    ("whiteBright", 97, DEFAULT_FOREGROUND),
    ("bgGray", 100, DEFAULT_BACKGROUND),
    ("bgRedBright", 101, DEFAULT_BACKGROUND),
    ("bgGreenBright", 102, DEFAULT_BACKGROUND),
    ("bgYellowBright", 103, DEFAULT_BACKGROUND),
    ("bgBlueBright", 104, DEFAULT_BACKGROUND),
    ("bgMagentaBright", 105, DEFAULT_BACKGROUND),
    ("bgCyanBright", 106, DEFAULT_BACKGROUND),
    ("bgWhiteBright", 107, DEFAULT_BACKGROUND),
];
/// `defineColorAlias(target, alias)` calls, as (alias, target).
pub(crate) const COLOR_ALIASES: &[(&str, &str)] = &[
    ("grey", "gray"),
    ("blackBright", "gray"),
    ("bgGrey", "bgGray"),
    ("bgBlackBright", "bgGray"),
    ("faint", "dim"),
    ("crossedout", "strikethrough"),
    ("strikeThrough", "strikethrough"),
    ("crossedOut", "strikethrough"),
    ("conceal", "hidden"),
    ("swapColors", "inverse"),
    ("swapcolors", "inverse"),
    ("doubleUnderline", "doubleunderline"),
];
/// `inspect.styles`.
pub(crate) const STYLES: &[(&str, &str)] = &[
    ("special", "cyan"),
    ("number", "yellow"),
    ("bigint", "yellow"),
    ("boolean", "yellow"),
    ("undefined", "grey"),
    ("null", "bold"),
    ("string", "green"),
    ("symbol", "green"),
    ("date", "magenta"),
    ("regexp", "red"),
    ("module", "underline"),
];

/// `builtInObjects`: global constructors whose prototype `toString` counts as built in.
pub(super) const BUILT_IN_OBJECTS: &[&str] = &[
    "Object",
    "Function",
    "Array",
    "Number",
    "Boolean",
    "String",
    "Symbol",
    "Date",
    "Promise",
    "RegExp",
    "Error",
    "AggregateError",
    "EvalError",
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "TypeError",
    "URIError",
    "ArrayBuffer",
    "Uint8Array",
    "Int8Array",
    "Uint16Array",
    "Int16Array",
    "Uint32Array",
    "Int32Array",
    "Float32Array",
    "Float64Array",
    "Uint8ClampedArray",
    "BigUint64Array",
    "BigInt64Array",
    "DataView",
    "Map",
    "BigInt",
    "Set",
    "WeakMap",
    "WeakSet",
    "Proxy",
    "Reflect",
    "SharedArrayBuffer",
    "WeakRef",
    "FinalizationRegistry",
    "Float16Array",
    "Iterator",
];

/// The original functions and symbols the formatter reads, captured once (`primordials`).
pub(crate) const PRIMORDIALS: &[(&str, &[&str])] = &[
    ("functionToString", &["Function", "prototype", "toString"]),
    ("regexpToString", &["RegExp", "prototype", "toString"]),
    ("dateToISOString", &["Date", "prototype", "toISOString"]),
    ("dateToString", &["Date", "prototype", "toString"]),
    ("symbolToString", &["Symbol", "prototype", "toString"]),
    ("errorToString", &["Error", "prototype", "toString"]),
    ("objectToString", &["Object", "prototype", "toString"]),
    ("toStringTag", &["Symbol", "toStringTag"]),
    ("iterator", &["Symbol", "iterator"]),
    ("toPrimitive", &["Symbol", "toPrimitive"]),
    ("symbolFor", &["Symbol", "for"]),
    ("Error", &["Error"]),
    ("jsonStringify", &["JSON", "stringify"]),
    ("parseInt", &["Number", "parseInt"]),
    ("parseFloat", &["Number", "parseFloat"]),
    ("Number", &["Number"]),
    ("String", &["String"]),
    ("Uint8Array", &["Uint8Array"]),
    ("setHas", &["Set", "prototype", "has"]),
    ("mapHas", &["Map", "prototype", "has"]),
    ("mapGet", &["Map", "prototype", "get"]),
];
