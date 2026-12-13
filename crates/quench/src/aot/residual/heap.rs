//! The heap of a residual program (`kinds`): objects of classes whose layouts the analysis
//! solves with the program. A class is its constructor's function; its fields are those the
//! constructor and later stores write, in the order of their first store, each a word of the
//! kind joined over every store to it. A function that hands no object to its caller owns the
//! objects it allocates, which die when it returns (`mark_regions`).

use super::kinds::{Intrinsic, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::typed_ir::IntRange;

#[path = "heap/access.rs"]
mod access;
#[path = "heap/arrays.rs"]
mod arrays;
#[path = "heap/captures.rs"]
mod captures;
#[path = "heap/classes.rs"]
mod classes;
#[path = "heap/construct.rs"]
mod construct;
#[path = "heap/narrow.rs"]
mod narrow;
#[path = "heap/this_fields.rs"]
mod this_fields;

pub(super) use access::{load_field, store_field, store_named_key, store_target, written_object};
pub(super) use arrays::{
    define_constants, define_element, literal_length, observe_identity, pushed_kind, store_element,
};
pub(super) use captures::{
    capture, capture_home, capture_stores, captured, captures, read_boxes, scopes, store_capture,
};
pub(super) use classes::share_prototypes;
pub(super) use construct::{ERRORS, construct, define_literal, failure, object_literal};
pub(super) use narrow::{narrowed, pointer_rank};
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
    /// The fields (class, atom) that hold integers past int32 as int32s, which each store checks (`held_integer`).
    pub(super) checked: Vec<(u32, u32)>,
    /// The growing arrays (by site) whose elements hold integers past int32 as int32s, which each store checks, as a
    /// field of `checked` does (`held_integer`).
    pub(super) held_elements: Vec<(u32, u32)>,
    /// Whether the image checks a fact the analysis assumed and restarts on the engine where one fails: it then
    /// withholds its output until it ends (`fallback`).
    pub(super) restarts: bool,
    /// The run this analysis is of: its host and what it assumed (`Run`).
    pub(super) run: std::rc::Rc<Run>,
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

/// The intrinsic constructors whose prototypes the program may store methods on, beside `Object.prototype`: their
/// methods are no array's or string's read the image models, so they fold as the closures they are.
const PROTOTYPED: [Intrinsic; 2] = [Intrinsic::Array, Intrinsic::String];
/// The prototypes past every class's: `PROTOTYPED`'s, then `Object.prototype`.
const INTRINSIC_PROTOTYPES: usize = PROTOTYPED.len() + 1;

/// One residual run's analysis, which every solve and re-solve of it shares through its facts: what runs the image,
/// and whether the analysis so far assumed a fact the image checks (`assume`).
#[derive(Debug)]
pub(super) struct Run {
    pub(super) host: super::kinds::Host,
    assumed: std::cell::Cell<bool>,
    /// The program's bytecodes, which the work budgets are counted per (`fund`).
    pub(super) instructions: usize,
    /// The state values the solves may still visit before the compile declines (`spend`).
    work_left: std::cell::Cell<u64>,
    /// The most state values one function's solve may hold, a value per slot per pc
    /// (`tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION`).
    state_limit: u64,
    /// The atoms of the names the program reads that no binding of the engine's realm holds (`residual::unbound_atoms`):
    /// a read of one raises its ReferenceError, and `typeof` of one is `"undefined"`.
    unbound: Vec<u32>,
    /// The parameters of the run's kind lattice, which every join reads (`kinds::Lattice`).
    pub(super) lattice: super::kinds::Lattice,
    /// Each frame slot a bound of the run was held to (`ops::holder`), as a bitset: a write of any other slot ends no
    /// bound, so it spares the scan of the state (`kinds::unbind`). It spans every function, so a bound that moved to
    /// another function's state is still counted.
    pub(super) holders: std::cell::RefCell<Vec<u64>>,
    /// What the solve under way read (`reuse`'s `Run::note`, `Run::take_reads`).
    pub(super) reads: std::cell::RefCell<super::reuse::Reads>,
    /// The enumerations and literal overwrites the solves proved since the driver last took them
    /// (`enumerate::request`, `overwritten::observe`, `Run::take_proved`).
    proved: std::cell::RefCell<Proved>,
}

/// What a run's solves proved for the driver to rewrite the program by (`Run::take_proved`).
#[derive(Default, Debug)]
pub(super) struct Proved {
    pub(super) enumerations: Vec<super::enumerate::Enumeration>,
    pub(super) overwrites: Vec<super::overwritten::Overwritten>,
}

impl Run {
    /// The run of an image `host` runs over a program of `instructions` bytecodes whose unbound names are `unbound`,
    /// which has assumed nothing yet, with the work budget of a first solve (`fund`).
    pub(super) fn of(
        host: super::kinds::Host,
        instructions: usize,
        unbound: Vec<u32>,
        lattice: super::kinds::Lattice,
    ) -> std::rc::Rc<Self> {
        let run = Self {
            host,
            assumed: std::cell::Cell::new(false),
            instructions,
            work_left: std::cell::Cell::new(0),
            state_limit: instructions as u64
                * quench_runtime::vm::tier_policy::RESIDUAL_STATE_VALUES_PER_INSTRUCTION,
            unbound,
            lattice,
            holders: std::cell::RefCell::default(),
            reads: std::cell::RefCell::default(),
            proved: std::cell::RefCell::default(),
        };
        run.fund(instructions);
        std::rc::Rc::new(run)
    }

    /// Notes what a solve proved, for the driver's next take.
    pub(super) fn prove(&self, prove: impl FnOnce(&mut Proved)) {
        prove(&mut self.proved.borrow_mut());
    }

    /// What the solves proved since the last call, which starts a new log.
    pub(super) fn take_proved(&self) -> Proved {
        std::mem::take(&mut *self.proved.borrow_mut())
    }

    /// Whether global name `atom` is one no binding of the engine's realm holds (`unbound`).
    pub(super) fn unbound(&self, atom: u32) -> bool {
        self.unbound.contains(&atom)
    }

    /// Whether `instruction` reads a name no binding holds outside `typeof`: it raises that name's ReferenceError,
    /// and nothing runs past it.
    pub(super) fn raises_unbound(
        &self,
        instruction: quench_runtime::bytecode::WideInstruction,
    ) -> bool {
        // The throwing name reads are the rows that decode under a proof of the name (`loaded_name_atom`).
        quench_runtime::staged::meaning_facts::loaded_name_atom(instruction)
            .is_some_and(|atom| self.unbound(atom))
    }

    /// Takes `values` from the work budget, or declines the compile once it is spent.
    pub(super) fn spend(&self, values: usize) -> Result<(), String> {
        match self.work_left.get().checked_sub(values as u64) {
            Some(rest) => {
                self.work_left.set(rest);
                Ok(())
            }
            None => {
                self.work_left.set(0);
                Err("the analysis spent its work budget".into())
            }
        }
    }

    /// Sets the work budget of a solve over `instructions` bytecodes (`tier_policy::RESIDUAL_WORK_PER_INSTRUCTION`).
    pub(super) fn fund(&self, instructions: usize) {
        self.fund_at(
            instructions,
            quench_runtime::vm::tier_policy::RESIDUAL_WORK_PER_INSTRUCTION,
        );
    }

    /// Sets the work budget of a solve over `instructions` bytecodes at `per_instruction` units each.
    pub(super) fn fund_at(&self, instructions: usize, per_instruction: u64) {
        self.work_left.set(instructions as u64 * per_instruction);
    }

    /// Whether the run has spent its work budget (`spend`).
    pub(super) fn exhausted(&self) -> bool {
        self.work_left.get() == 0
    }

    /// Refuses a solve whose states would hold `held` values, past the run's budget: the budget is spent with it.
    pub(super) fn holds(&self, held: u64) -> bool {
        let holds = held <= self.state_limit;
        if !holds {
            self.work_left.set(0);
        }
        holds
    }

    /// Whether the run has an exact fallback (`kinds::Host::Engine`), where a fact the analysis assumes is checked as
    /// it is made: an analysis that relies on it records that the image checks one (`assumed`).
    pub(super) fn assume(&self) -> bool {
        let fallback = self.fallback();
        self.assumed.set(self.assumed.get() || fallback);
        fallback
    }

    /// Whether the run has the exact fallback an assumption needs, noting no assumption (`assume` notes one).
    pub(super) fn fallback(&self) -> bool {
        self.host == super::kinds::Host::Engine
    }

    /// Whether the run's analysis assumed a fact the image checks, and restarts on the engine where one fails.
    pub(super) fn assumed(&self) -> bool {
        self.assumed.get()
    }
}

/// Facts are equal over the same host: what the analysis assumed is the run's, not a round's.
impl PartialEq for Run {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host
    }
}

/// Whether a field whose stores join to an `Integer` in `range` holds int32s instead, given whether it already does
/// (`held`). Joined over every store, an integer field that counts (a length, an index) widens past every bound to a
/// saturated one, which holds an infinity, so its sums may be NaN (∞ - ∞) and its readers' keys and sums are no
/// integers. Where the run has an exact fallback it holds int32s from then on (a field once held stays held, so the
/// join stays monotone): each store of a wider integer checks that it is one (`Emitter::converted_word`), and the
/// readers add and index as int32s.
fn held_integer(run: &Run, range: IntRange, held: bool) -> bool {
    let saturated =
        range.min == super::integral::INTEGRAL.min || range.max == super::integral::INTEGRAL.max;
    (held || saturated) && run.assume()
}

impl Facts {
    /// The facts of a program of `functions` functions and `classes` classes (`Bodies::classes`), before any store.
    pub(super) fn new(functions: usize, classes: usize, entry: u32, run: std::rc::Rc<Run>) -> Self {
        Self {
            parents: vec![None; functions],
            env: vec![Vec::new(); functions],
            classes: vec![Vec::new(); classes],
            methods: vec![Vec::new(); classes + INTRINSIC_PROTOTYPES],
            protos: vec![Val::Unset; classes + INTRINSIC_PROTOTYPES],
            clashed: Vec::new(),
            prototype_objects: Vec::new(),
            defaults: vec![Vec::new(); classes],
            arrays: Vec::new(),
            statics: vec![Vec::new(); functions + super::ops::INTRINSICS.len() + 1],
            grown: Vec::new(),
            stored: Vec::new(),
            compared: Vec::new(),
            popped: Vec::new(),
            sized: Vec::new(),
            boxed: BitSet::new(functions),
            entry,
            settled: false,
            checked: Vec::new(),
            held_elements: Vec::new(),
            restarts: false,
            run,
        }
    }

    /// Visits every kind the heap holds: environment locals, fields, methods, elements, statics, pushed values.
    pub(super) fn each_kind(&self, visit: &mut impl FnMut(&Val)) {
        self.env.iter().flatten().for_each(&mut *visit);
        let fields = self
            .classes
            .iter()
            .chain(&self.methods)
            .chain(&self.statics);
        fields.flatten().for_each(|(_, kind)| visit(kind));
        self.arrays
            .iter()
            .flat_map(|(_, elements)| elements)
            .for_each(&mut *visit);
        self.grown.iter().for_each(|(_, kind)| visit(kind));
    }

    /// Joins `value` into environment local `slot` of `function`. A concatenation is stored as the string value it
    /// makes (`Val::as_word`, `Emitter::converted_capture`). A captured counter climbs a step per round as a loop's
    /// does per pass, so it widens as a loop's head (`Val::head_join`): raytrace's counters took a round per constant.
    pub(super) fn store_env(&mut self, function: u32, slot: usize, value: &Val) {
        let Some(locals) = self.env.get_mut(function as usize) else {
            return;
        };
        if locals.len() <= slot {
            locals.resize(slot + 1, Val::Unset);
        }
        locals[slot] = locals[slot].head_join(&value.as_word(), &self.run.lattice);
    }

    /// Makes each environment of `scopes` a shared record.
    pub(super) fn box_scopes(&mut self, scopes: &[u32]) {
        for scope in scopes {
            self.boxed.checked_insert(*scope as usize);
        }
    }

    /// Whether `function`'s environment is a record its closures share, noted as a read of the solve under way.
    pub(super) fn is_boxed(&self, function: u32) -> bool {
        self.run.note(|reads| reads.boxed(function));
        self.boxed.contains(function as usize)
    }

    /// The function that made `function`'s closures, where known, noted as a read of the solve under way.
    pub(super) fn parent(&self, function: u32) -> Option<u32> {
        self.run.note(|reads| reads.parent(function));
        self.parents.get(function as usize).copied().flatten()
    }

    /// Whether `function` allocates its environment record at its entry (boxed, and not the entry's static one).
    pub(super) fn records(&self, function: u32) -> bool {
        function != self.entry && self.is_boxed(function)
    }

    /// Whether a closure of `function` holds its maker's environment record (`Val::Bound`): its maker records one.
    pub(super) fn bound(&self, function: u32) -> bool {
        self.parent(function)
            .is_some_and(|maker| self.records(maker))
    }

    /// Whether every store is joined (`settled`): a read the solve under way notes (`reuse::Reads::settled`).
    pub(super) fn settled(&self) -> bool {
        self.run.note(|reads| reads.settled = true);
        self.settled
    }
}
