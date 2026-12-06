//! What every register holds at every instruction of a residual program (`aot::residual`): a
//! numeric kind, a value the build knows whole (a closure, a text, a host object), or a
//! dynamic edge value (an argument's bytes). Solved forward per function, then across
//! functions until call sites and returns agree. An instruction outside the forms below
//! makes the program not residual, and the compile keeps its engine image.
use super::held::{Held, Ids};
use super::trails::LeTable;
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{
    Constant, Operand, OperandKind, Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::Operation;
use quench_runtime::staged::meaning_residual::{
    is_call_opcode, is_construct_opcode, is_define_array_element_opcode, is_forwarding_call_opcode,
    is_jump_opcode, is_load_const_opcode, is_make_closure_opcode, is_return_opcode,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use std::rc::Rc;

#[path = "kinds/analyze.rs"]
mod analyze;
#[path = "kinds/calls.rs"]
mod calls;
#[path = "kinds/fixpoint.rs"]
mod fixpoint;
#[path = "kinds/join.rs"]
mod join;
#[path = "kinds/propagate.rs"]
mod propagate;
#[path = "kinds/raise.rs"]
mod raise;
#[path = "kinds/solve.rs"]
mod solve;
#[path = "kinds/tags.rs"]
mod tags;
#[path = "kinds/transfer.rs"]
mod transfer;
#[path = "kinds/val.rs"]
mod val;

use analyze::*;
use calls::*;
use fixpoint::*;
use join::*;
use propagate::*;
use raise::*;
use solve::*;
use tags::*;
use transfer::*;
use val::*;

pub(super) use analyze::{analyze, exhausted, lowered};
pub(super) use calls::copy_target;
pub(super) use fixpoint::analyze_bodies;
pub(super) use join::{total_max, total_min};
pub(super) use raise::{called, faulting_object, handler, raises_unbound, unbound};
pub(super) use solve::unhomed;
pub(super) use transfer::{constant, is_int32, number_kind, operand, present, register, transfer};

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

/// An element key's kind as a read of an array the key may not bound reads it: a `Below` index proves its own array's
/// reads in bounds alone (`trails::in_bounds`), so of any other array it is the int32 it is.
pub(super) fn index_kind(kind: Val) -> Val {
    match kind {
        Val::Below(_, range) => Val::Int(range),
        kind => kind,
    }
}

/// A register's value at one instruction, ordered by `join`.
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
    /// `substr` read from an edge row's ASCII string: its call from a Static start is the bytes past it (`text_units`).
    Substr,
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
    pub(super) states: Vec<Option<Vec<Val>>>,
    /// The relations between int registers that hold at each pc, beside its `states` (`trails::LeTable`).
    pub(super) relations: Vec<LeTable>,
    /// Whether the objects it allocates die when it returns (`heap::owns_region`).
    pub(super) region: bool,
    /// Each loop's element-access summary, by head pc (`loop_access`).
    pub(super) loops: super::loop_access::Table,
    /// Why an instruction it reaches has no residual, each naming its pc: nothing runs past a refused instruction, and
    /// the program is refused with every function's refusals at once (`refused`).
    pub(super) refusals: Vec<String>,
    /// The array unions (`Val::Arrays`) its `states` hold, in their order: what each round's `union::link_arrays`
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
            states: Vec::new(),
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
    /// The thresholds a widening bound stops at (`widened`), sorted, set by `analyze` for its run: every int32
    /// constant of the program, and the ones it compares a value with (`compared_constants`), which the late rounds of
    /// a solve keep (`LATE_WIDENING`).
    static THRESHOLDS: std::cell::RefCell<[Vec<i64>; 2]> = const { std::cell::RefCell::new([Vec::new(), Vec::new()]) };
    /// Whether the solve under way has run `tier_policy::RESIDUAL_THRESHOLD_ROUNDS` rounds past the last one that
    /// reached a new function: its widening stops only at compared constants.
    static LATE_WIDENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The atoms of the names the program reads that no binding of the engine's realm holds (`super::unbound`), set
    /// by `analyze` for its run: a read of one raises its ReferenceError, and `typeof` of one is `"undefined"`.
    static UNBOUND: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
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
