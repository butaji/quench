//! What every register holds at every instruction of a residual program (`aot::residual`): a
//! numeric kind, a value the build knows whole (a closure, a text, a host object), or a
//! dynamic edge value (an argument's bytes). Solved forward per function, then across
//! functions until call sites and returns agree. An instruction outside the forms below
//! makes the program not residual, and the compile keeps its engine image.
use super::held::{Held, Ids};
use super::trails::{self, LeTable};
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{
    Constant, Operand, OperandKind, Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::meaning_residual::{
    is_call_opcode, is_construct_opcode, is_define_array_element_opcode, is_forwarding_call_opcode,
    is_load_const_opcode, is_make_closure_opcode, is_return_opcode,
};
use quench_runtime::staged::{Operation, TruthRule};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use std::rc::Rc;

#[path = "kinds/analyze.rs"]
mod analyze;
#[path = "kinds/fixpoint.rs"]
mod fixpoint;
#[path = "kinds/function.rs"]
mod function;
#[path = "kinds/group.rs"]
mod group;
#[path = "kinds/join.rs"]
mod join;
#[path = "kinds/reach.rs"]
mod reach;
#[path = "kinds/transfer.rs"]
mod transfer;
#[path = "kinds/val.rs"]
mod val;
#[path = "kinds/val_objects.rs"]
mod val_objects;
pub(super) use analyze::*;
pub(super) use fixpoint::*;
pub(super) use function::*;
pub(super) use group::*;
pub(super) use join::*;
pub(super) use reach::*;
pub(super) use transfer::*;

/// The one array a `Length` and a `Below` hold to: its literal's site, and the frame slot (a register or a local) that
/// held it where its length was read (`ops::holder`). Two arrays of one site are told apart by the slot, which keeps
/// the array until a write of the slot ends the bound (`unbind`); a length read through no slot holds to `UNHELD`,
/// which no read's base matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) struct Bound {
    pub(in crate::aot::residual) site: (u32, u32),
    pub(in crate::aot::residual) holder: u16,
}

/// The holder of a length read through no frame slot (`Bound`).
pub(in crate::aot::residual) const UNHELD: u16 = u16::MAX;

/// Ends each bound of `state` that holds to frame slot `slot`, which an instruction rewrites: a `Below` index is then
/// the int32 it is, a `Length` the count it was.
pub(in crate::aot::residual) fn unbind(state: &mut [Val], slot: usize) {
    if !holds_bounds(slot) {
        return;
    }
    for kind in state.iter_mut() {
        *kind = match kind {
            Val::Below(bound, range) if usize::from(bound.holder) == slot => Val::Int(*range),
            Val::Length(bound) if usize::from(bound.holder) == slot => {
                Val::Int(IntRange::NON_NEGATIVE)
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
        || HOLDERS.with(|holders| {
            holders
                .borrow()
                .get(word)
                .is_some_and(|bits| bits & mask != 0)
        })
}

/// An element key's kind as a read of an array the key may not bound reads it: a `Below` index proves its own array's
/// reads in bounds alone (`trails::in_bounds`), and a `Length` names its own array's end, so of any other array each is
/// the int32 it is.
pub(in crate::aot::residual) fn index_kind(kind: Val) -> Val {
    match kind {
        Val::Below(..) | Val::Length(_) => Val::Int(kind.range().unwrap_or(IntRange::FULL)),
        kind => kind,
    }
}

/// A register's value at one instruction, ordered by `join`.
/// Which string method cuts a run-time string (`Val::Substring`): `substring`, or `slice` from a start at least 0, where
/// the two agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) enum Cut {
    Substring,
    Slice,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::aot::residual) enum Val {
    /// No path has defined it yet.
    Unset,
    /// The result of a call that raises and never returns (Lua's `error`): the call has no successor
    /// (`fixpoint::propagate`).
    Raised,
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
    /// A Lua chunk's global table, the one name its front-end loads (`quench_lua::compiler::GLOBAL_ENV_NAME`): its
    /// globals are this table's fields (`ops::lua_global`).
    LuaGlobals,
    /// A host function of the Lua realm, by its index in the host's function table, that a global binds
    /// (`builtins::lua_function`): a Static value, since no store of the closed program reaches a global. Its call
    /// answers from the argument kinds (`builtins::host_call`).
    HostFunction(u32),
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
    Matcher(crate::aot::residual::regexp::Method),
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
pub(in crate::aot::residual) enum Intrinsic {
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
