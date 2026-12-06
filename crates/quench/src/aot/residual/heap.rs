//! The heap of a residual program (`kinds`): objects of classes whose layouts the analysis
//! solves with the program. A class is its constructor's function; its fields are those the
//! constructor and later stores write, in the order of their first store, each a word of the
//! kind joined over every store to it. A function that hands no object to its caller owns the
//! objects it allocates, which die when it returns (`mark_regions`).
#[path = "heap/arrays.rs"]
mod arrays;
#[path = "heap/captures.rs"]
mod captures;
#[path = "heap/comparisons.rs"]
mod comparisons;
#[path = "heap/construction.rs"]
mod construction;
#[path = "heap/facts.rs"]
mod facts;
#[path = "heap/fields.rs"]
mod fields;
#[path = "heap/this_fields.rs"]
mod this_fields;

use super::held::Held;
use super::kinds::{Call, Context, Intrinsic, Val, operand, register};
use super::trails::{self, LeTable};
use super::{bodies, kinds, ops, reuse, union};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    ConstructArguments, Operand, RegisterWindow, Traits, WideInstruction,
};
use quench_runtime::typed_ir::IntRange;
use std::borrow::Cow;

use arrays::sized_holes;
pub(super) use arrays::{define_constants, define_element, literal_length, store_element};
use captures::forget_captures;
pub(super) use captures::{
    capture, capture_home, captured, captures, read_boxes, scopes, store_capture,
};
pub(super) use comparisons::{narrowed, observe_identity, pointer_rank};
pub(super) use construction::{ERRORS, construct, failure};
pub(super) use facts::share_prototypes;
pub(super) use fields::{define_literal, load_field, object_literal, store_field, written_object};
use this_fields::field_homes;
pub(super) use this_fields::{
    called_out, entry_fields, field_lookup_if_role, forwarded, publish, this_atom, this_fields,
    this_home,
};

/// The bytes of an object field: a word, whatever its kind (the sealed record rows' own).
pub(super) use quench_runtime::staged::sealed::FIELD_BYTES;

/// The bytes past address 0 that no mapping holds (the first page): a read of a null object's
/// field there faults, so a maybe-null object's field read needs no test.
pub(super) const NULL_FAULT_BYTES: usize = 4096;

/// What the analysis knows of the heap, joined over a round's stores.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Facts {
    /// The function whose frame made each closure (`MakeClosure`), whose environment its
    /// captures read.
    pub(super) parents: Vec<Option<u32>>,
    /// Each function's environment locals, joined over every store to them.
    pub(super) env: Vec<Vec<Val>>,
    /// Each class's fields: their atoms, in the order of the first store, and their kinds.
    pub(super) classes: Vec<Vec<(u32, Val)>>,
    /// Each class's methods, stored on its prototype: atom and closure, joined over every store
    /// (two closures for one atom join to `Top`, which no call reads).
    pub(super) methods: Vec<Vec<(u32, Val)>>,
    /// Each class's prototype where the program replaced it (`C.prototype = v`), by class, joined over every such
    /// store: an object of another class, whose class's prototype chain is the next link
    /// (`inheritsFrom`'s `new Inheriter()`), or another class's prototype, which it then is (an alias). `Unset` keeps
    /// the prototype the constructor was made with, whose next link is `Object.prototype`. The entry past every class
    /// is `Object.prototype`'s, whose methods are those the program stores there (`object_prototype`).
    pub(super) protos: Vec<Val>,
    /// Each class whose prototype two replacements set to different objects: one closure the maker makes per call
    /// (`Class.create`'s), whose calls the analysis then copies per site so each makes a class of its own
    /// (`kinds::group_sites`).
    pub(super) clashed: Vec<u32>,
    /// Each class an object of which some store set as a class's prototype (`store_prototype`), in the order first
    /// seen: a call passing objects of two such classes takes a copy per class (`kinds::enter`), so each replacement
    /// stays an object of one class.
    pub(super) prototype_objects: Vec<u32>,
    /// Each class's fields its prototype holds `null` for (`C.prototype.f = null`): a field of the class whose
    /// every object starts with `null` there, which its construction writes, until its own store shadows it.
    pub(super) defaults: Vec<Vec<u32>>,
    /// Each array literal's elements by its site (function, pc), joined over every definition.
    pub(super) arrays: Vec<((u32, u32), Vec<Val>)>,
    /// Each closure's own fields (`C.x = v` on a function the build knows whole), by function: their atoms, in
    /// the order of the first store, and their kinds joined over every store. A field whose kind is a value the
    /// build holds whole folds; any other is a word of the closure's static record (`Emitter::statics`).
    pub(super) statics: Vec<Vec<(u32, Val)>>,
    /// Each array literal a `push` grows, by its site (function, pc), and the kind joined over every value pushed:
    /// its words are a record of its length, its values' address and their capacity (`GROWN_*`), the values a word
    /// each, which the push edge grows.
    pub(super) grown: Vec<((u32, u32), Val)>,
    /// Each growing array a `pop` shrinks, by its site: its length may fall, so no comparison bounds an index below
    /// it for a later read (`ops::bounded`), and a read tests its key against the length word.
    pub(super) popped: Vec<(u32, u32)>,
    /// Each array literal an indexed store (`SetIndex`) writes after its definitions, by its site: its elements
    /// are joined over those stores too, so no read keeps one in a variable (`Emitter::element_key`).
    pub(super) stored: Vec<(u32, u32)>,
    /// Each array literal a comparison reads the identity of, by its site (`observe_identity`): its arrays stay apart.
    pub(super) compared: Vec<(u32, u32)>,
    /// Each `new Array(n)` of an `n` the build knows, by its site: `n`, the count of words its holes take
    /// (`literal_length`).
    pub(super) sized: Vec<((u32, u32), usize)>,
    /// Per function, whether its environment is a record its closures share: a capture reads a slot of it that
    /// differs between activations, or writes one. The entry's (the module body's, which runs once) is a static
    /// record; any other function's is allocated at its entry, and a closure it makes holds its address
    /// (`Val::Bound`).
    pub(super) boxed: BitSet,
    /// The entry function, the module body.
    pub(super) entry: u32,
    /// Whether the stores have settled: a round reached the fixpoint with every store the program makes joined, so a
    /// field no store writes is absent from its class, and an object's read of it is `undefined` (`load_field`).
    pub(super) settled: bool,
}

/// The word of a grown array's record that holds its length, an int32.
pub(super) const GROWN_LENGTH: usize = 0;
/// The word that holds the address of its values.
pub(super) const GROWN_VALUES: usize = 1;
/// The word that holds its values' capacity.
pub(super) const GROWN_CAPACITY: usize = 2;
/// The words of its record: its length, its values' address, their capacity.
pub(super) const GROWN_WORDS: usize = 3;
/// The values a grown array's record holds past its words from its construction, its first capacity: a growing
/// array's values move out only past them (`arena::quench_array_push`), as the C analogue's first block holds four.
pub(super) const INLINE_VALUES: usize = 4;
