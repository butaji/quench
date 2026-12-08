//! The heap of a residual program (`kinds`): objects of classes whose layouts the analysis
//! solves with the program. A class is its constructor's function; its fields are those the
//! constructor and later stores write, in the order of their first store, each a word of the
//! kind joined over every store to it. A function that hands no object to its caller owns the
//! objects it allocates, which die when it returns (`mark_regions`).
use super::kinds::{operand, register, Call, Context, Intrinsic, Val};
use super::trails::{self, LeTable};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::{
    ConstructArguments, Operand, RegisterWindow, Traits, WideInstruction,
};
use quench_runtime::typed_ir::IntRange;
use std::borrow::Cow;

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
    pub(super) boxed: Vec<bool>,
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

std::thread_local! {
    /// Whether the engine runs the program again where an assumed fact fails its check (`kinds::Host::Engine`), set
    /// by `begin`.
    static FALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ASSUMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts the analysis of a program whose run has (`fallback`) or lacks an exact fallback.
pub(super) fn begin(fallback: bool) {
    FALLBACK.with(|cell| cell.set(fallback));
    ASSUMED.with(|cell| cell.set(false));
}

/// Whether a field whose stores join to an `Integer` in `range` holds int32s instead, given whether it already does
/// (`held`). Joined over every store, an integer field that counts (a length, an index) widens past every bound to a
/// saturated one, which holds an infinity, so its sums may be NaN (∞ - ∞) and its readers' keys and sums are no
/// integers. Where the run has an exact fallback it holds int32s from then on (a field once held stays held, so the
/// join stays monotone): each store of a wider integer checks that it is one (`Emitter::converted_word`), and the
/// readers add and index as int32s.
fn held_integer(range: IntRange, held: bool) -> bool {
    let saturated =
        range.min == super::integral::INTEGRAL.min || range.max == super::integral::INTEGRAL.max;
    (held || saturated) && assume()
}

/// Whether the run has an exact fallback (`begin`), where a fact the analysis assumes is checked as it is made: an
/// analysis that relies on it records that the image checks one (`assumed`).
pub(super) fn assume() -> bool {
    let fallback = fallback();
    ASSUMED.with(|cell| cell.set(cell.get() || fallback));
    fallback
}

/// Whether the run has the exact fallback an assumption needs, noting no assumption (`assume` notes one).
pub(super) fn fallback() -> bool {
    FALLBACK.with(std::cell::Cell::get)
}

/// Whether the analysis since `begin` assumed a fact the image checks, and restarts on the engine where one fails.
pub(super) fn assumed() -> bool {
    ASSUMED.with(std::cell::Cell::get)
}

impl Facts {
    /// The facts of a program of `functions` functions and `classes` classes (`Bodies::classes`), before any store.
    pub(super) fn new(functions: usize, classes: usize, entry: u32) -> Self {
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
            boxed: vec![false; functions],
            entry,
            settled: false,
            checked: Vec::new(),
            held_elements: Vec::new(),
            restarts: false,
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
        locals[slot] = locals[slot].head_join(&value.as_word());
    }

    /// Joins `value` into field `atom` of `class`, which gains the field at its end. A concatenation is stored as the
    /// string value it makes (`Val::as_word`, `Emitter::converted_store`).
    pub(super) fn store_field(&mut self, class: u32, atom: u32, value: &Val) {
        let Some(fields) = self.classes.get_mut(class as usize) else {
            return;
        };
        let value = &value.as_word();
        let joined = match fields.iter_mut().find(|(field, _)| *field == atom) {
            Some((_, kind)) => kind,
            None => {
                fields.push((atom, Val::Unset));
                &mut fields.last_mut().expect("the field just pushed").1
            }
        };
        let field = (class, atom);
        *joined = match joined.join(value) {
            Val::Integer(range) if held_integer(range, self.checked.contains(&field)) => {
                if !self.checked.contains(&field) {
                    self.checked.push(field);
                }
                Val::Int(IntRange::FULL)
            }
            kind => kind,
        };
    }

    /// Joins `value` into own field `atom` of closure `function`, which gains the field at its end.
    fn store_static(&mut self, function: u32, atom: u32, value: &Val) {
        let Some(fields) = self.statics.get_mut(function as usize) else {
            return;
        };
        match fields.iter_mut().find(|(field, _)| *field == atom) {
            Some((_, kind)) => *kind = kind.join(value),
            None => fields.push((atom, value.clone())),
        }
    }

    /// The static record of a value the build holds whole whose own fields the program stores: a closure's (its
    /// function index), an intrinsic constructor's, or `Math`'s (the one past every other).
    pub(super) fn record(&self, value: &Val) -> Option<u32> {
        match value {
            Val::Closure(function) => Some(*function),
            Val::Math => Some(self.statics.len() as u32 - 1),
            // Each intrinsic constructor's record is past the functions', before `Math`'s, in `ops::INTRINSICS` order.
            Val::Constructor(intrinsic) => super::ops::INTRINSICS
                .iter()
                .position(|(_, at)| at == intrinsic)
                .map(|at| (self.statics.len() - 1 - super::ops::INTRINSICS.len() + at) as u32),
            _ => None,
        }
    }

    /// The index and kind of own field `atom` of closure `function`.
    pub(super) fn static_field(&self, function: u32, atom: u32) -> Option<(usize, &Val)> {
        self.statics
            .get(function as usize)?
            .iter()
            .enumerate()
            .find(|(_, (field, _))| *field == atom)
            .map(|(at, (_, kind))| (at, kind))
    }

    /// Joins `value` into method `atom` of `class`'s prototype.
    fn store_method(&mut self, class: u32, atom: u32, value: &Val) {
        let Some(methods) = self.methods.get_mut(class as usize) else {
            return;
        };
        match methods.iter_mut().find(|(method, _)| *method == atom) {
            Some((_, kind)) => *kind = kind.join(value),
            None => methods.push((atom, value.clone())),
        }
    }

    /// The closure method `atom` of `class` is, where the first link of its prototype chain holding `atom`
    /// (`inherited`) holds one closure: its prototype's own methods, then each next link's (`protos`), ending at
    /// `Object.prototype`'s. A link that is an object (a prototype replaced by a literal, `C.prototype = { m: function
    /// () {} }`) holds its own fields first, which answer whatever their kind: a later link's method is not read past
    /// them.
    pub(super) fn method(&self, class: u32, atom: u32) -> Option<&Val> {
        self.inherited(class, atom)
            .filter(|kind| matches!(kind, Val::Closure(_)))
    }

    /// What an object of `class` that holds no own field `atom` reads: the first link of its prototype chain that holds
    /// it, as a field of a replacing object or a method.
    pub(super) fn inherited(&self, class: u32, atom: u32) -> Option<&Val> {
        self.find_link(class, |at, object| {
            let own = object
                .and_then(|object| self.field(object, atom))
                .map(|(_, kind)| kind);
            own.or_else(|| {
                self.methods
                    .get(at as usize)?
                    .iter()
                    .find(|(method, _)| *method == atom)
                    .map(|(_, kind)| kind)
            })
        })
    }

    /// Whether a link of `class`'s prototype chain holds field `atom` (`field`), which an object of `class` reads.
    pub(super) fn inherits_field(&self, class: u32, atom: u32) -> bool {
        self.find_link(class, |at, object| self.field(object.unwrap_or(at), atom))
            .is_some()
    }

    /// The first link of `class`'s prototype chain `find` answers for: each link is a prototype (`prototype`), then the
    /// next link (`protos`), ending at `Object.prototype`'s. `find` learns the class of the object the link is (another
    /// link's replacement), whose own fields it holds: that class itself, a copy's apart from its original's, whose
    /// prototype the link's `prototype` aliases. A chain is at most every class long.
    pub(super) fn find_link<T>(
        &self,
        class: u32,
        find: impl Fn(u32, Option<u32>) -> Option<T>,
    ) -> Option<T> {
        let (mut at, mut object) = (class, None);
        for _ in 0..self.methods.len() {
            at = self.prototype(at);
            if let Some(found) = find(at, object) {
                return Some(found);
            }
            (at, object) = match self.protos.get(at as usize)? {
                _ if at == self.object_prototype() => return None,
                Val::Object(next) => (*next, Some(*next)),
                _ => (self.object_prototype(), None),
            };
        }
        None
    }

    /// The classes whose objects replace the prototypes of two classes or more: one layout would join the fields each
    /// replacement holds of its own, so each construction of such a class takes a copy (`kinds::group_sites`).
    pub(super) fn replacing_classes(&self) -> quench_runtime::bitset::BitSet {
        let mut once = quench_runtime::bitset::BitSet::new(self.protos.len());
        let mut twice = quench_runtime::bitset::BitSet::new(self.protos.len());
        for proto in &self.protos {
            match proto {
                Val::Object(class) if !once.insert_growing(*class as usize) => {
                    twice.insert_growing(*class as usize);
                }
                _ => {}
            }
        }
        twice
    }

    /// The class whose prototype `class`'s prototype is: its own, or the one its replacement aliases.
    pub(super) fn prototype(&self, class: u32) -> u32 {
        let mut at = class;
        for _ in 0..self.protos.len() {
            match self.protos.get(at as usize) {
                Some(Val::Prototype(alias)) if *alias != at => at = *alias,
                _ => break,
            }
        }
        at
    }

    /// The index of `Object.prototype` among the prototypes (`Val::Prototype`), past every class's.
    pub(super) fn object_prototype(&self) -> u32 {
        self.methods.len() as u32 - 1
    }

    /// The index among the prototypes of intrinsic constructor `intrinsic`'s (`PROTOTYPED`), before `Object.prototype`'s,
    /// its chain's next link.
    pub(super) fn intrinsic_prototype(&self, intrinsic: Intrinsic) -> Option<u32> {
        let at = PROTOTYPED.iter().position(|prototyped| *prototyped == intrinsic)?;
        Some(self.object_prototype() - (PROTOTYPED.len() - at) as u32)
    }

    /// Joins a replacement of `class`'s prototype (`C.prototype = value`): an object, or another class's prototype.
    fn store_prototype(&mut self, class: u32, value: &Val) -> Result<(), String> {
        let objects = match value {
            Val::Object(object) => vec![*object],
            Val::Union(classes, _) => classes.get().to_vec(),
            _ => Vec::new(),
        };
        for object in objects {
            if !self.prototype_objects.contains(&object) {
                self.prototype_objects.push(object);
            }
        }
        let Some(proto) = self.protos.get_mut(class as usize) else {
            return Err("a prototype of no class".into());
        };
        let joined = proto.join(value);
        match joined {
            Val::Unset | Val::Object(_) | Val::Prototype(_) => {
                *proto = joined;
                Ok(())
            }
            other => {
                if !self.clashed.contains(&class) {
                    self.clashed.push(class);
                }
                Err(format!("a prototype replaced by {other:?}"))
            }
        }
    }

    /// Makes each environment of `scopes` a shared record.
    pub(super) fn box_scopes(&mut self, scopes: &[u32]) {
        for scope in scopes {
            if let Some(boxed) = self.boxed.get_mut(*scope as usize) {
                *boxed = true;
            }
        }
    }

    /// Whether `function`'s environment is a record its closures share, noted as a read of the solve under way.
    pub(super) fn is_boxed(&self, function: u32) -> bool {
        super::reuse::note(|reads| reads.boxed(function));
        self.boxed.get(function as usize) == Some(&true)
    }

    /// The function that made `function`'s closures, where known, noted as a read of the solve under way.
    pub(super) fn parent(&self, function: u32) -> Option<u32> {
        super::reuse::note(|reads| reads.parent(function));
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

    /// Joins `value` into the values the array literal at `site` grows by.
    pub(super) fn push(&mut self, site: (u32, u32), value: &Val) {
        let held = self.held_elements.contains(&site);
        let value = &match value {
            Val::Integer(range) if held_integer(*range, held) => {
                if !held {
                    self.held_elements.push(site);
                }
                Val::Int(IntRange::FULL)
            }
            value => value.clone(),
        };
        match self.grown.iter_mut().find(|(at, _)| *at == site) {
            Some((_, kind)) => *kind = kind.join(value),
            None => self.grown.push((site, value.clone())),
        }
    }

    /// The kind of every value the array literal at `site` grows by, where a `push` grows it.
    pub(super) fn grown(&self, site: (u32, u32)) -> Option<&Val> {
        super::reuse::note(|reads| reads.array(site));
        self.grown
            .iter()
            .find(|(at, _)| *at == site)
            .map(|(_, kind)| kind)
    }

    /// Sets the kind of every value the growing array at `site` holds (`union::link_arrays`).
    pub(super) fn set_grown(&mut self, site: (u32, u32), kind: &Val) {
        if let Some((_, value)) = self.grown.iter_mut().find(|(at, _)| *at == site) {
            *value = kind.clone();
        }
    }

    /// The kind of every value of the array literal at `site`: those a push grows it by, or its elements joined.
    pub(super) fn values(&self, site: (u32, u32)) -> Val {
        super::reuse::note(|reads| reads.array(site));
        match self.grown(site) {
            Some(kind) => kind.clone(),
            None => self.arrays.iter().find(|(at, _)| *at == site).map_or(
                Val::Unset,
                |(_, elements)| {
                    elements
                        .iter()
                        // The elements side by side, not a chain of joins: their hull, no bound widened.
                        .fold(Val::Unset, |kind, element| kind.hull(element))
                },
            ),
        }
    }

    /// The kind of element `index` of the array literal built at `site`.
    pub(super) fn element(&self, site: (u32, u32), index: usize) -> Option<&Val> {
        super::reuse::note(|reads| reads.array(site));
        self.arrays.iter().find(|(at, _)| *at == site)?.1.get(index)
    }

    /// The index and kind of field `atom` of `class`: a read of that field, or of the layout where it has none.
    pub(super) fn field(&self, class: u32, atom: u32) -> Option<(usize, &Val)> {
        let found = self
            .classes
            .get(class as usize)?
            .iter()
            .enumerate()
            .find(|(_, (field, _))| *field == atom)
            .map(|(at, (_, kind))| (at, kind));
        super::reuse::note(|reads| {
            reads.class((
                class,
                found.map_or(super::reuse::LAYOUT, |(at, _)| at as u32 + 1),
            ))
        });
        found
    }

    /// Whether every store is joined (`settled`): a read the solve under way notes (`reuse::Reads::settled`).
    pub(super) fn settled(&self) -> bool {
        super::reuse::note(|reads| reads.settled = true);
        self.settled
    }

    /// The bytes of an object of `class`.
    pub(super) fn size(&self, class: u32) -> usize {
        super::reuse::note(|reads| reads.class((class, super::reuse::LAYOUT)));
        self.classes.get(class as usize).map_or(0, Vec::len).max(1) * FIELD_BYTES
    }
}

/// Each specialized copy of a constructor shares its origin's prototype (`protos`): its methods are the origin's, while
/// its fields are its own (`construct`). A closure a copy makes keeps its own prototype, as its own replacement joins.
pub(super) fn share_prototypes(facts: &mut Facts, origins: impl Iterator<Item = (usize, usize)>) {
    for (function, origin) in origins.filter(|(function, origin)| function != origin) {
        if let Some(proto) = facts.protos.get_mut(function) {
            *proto = Val::Prototype(origin as u32);
        }
    }
}

/// The functions whose environments a capture `depth` scopes out of `function` walks: its maker, then each maker
/// out, the last the one whose environment holds the slot; empty where a maker is not known yet.
pub(super) fn scopes(facts: &Facts, function: u32, depth: u16) -> Vec<u32> {
    let mut scopes = Vec::new();
    let mut frame = facts.parent(function);
    for _ in 0..=depth {
        let Some(at) = frame else {
            return Vec::new();
        };
        scopes.push(at);
        frame = facts.parent(at);
    }
    scopes
}

/// The captures `code` reads or writes, as (depth, slot), each once, in order.
pub(super) fn captures(code: &[WideInstruction]) -> Vec<(u16, u16)> {
    capture_sites(code, |instruction| {
        instruction.op().traits().has(Traits::CAPTURE_LOAD)
    })
}

/// The captures `code` writes, as (depth, slot), each once, in order.
pub(super) fn capture_stores(code: &[WideInstruction]) -> Vec<(u16, u16)> {
    capture_sites(code, |_| false)
}

/// The captures of `code`'s capture stores and of the other instructions `also` keeps, as (depth, slot), each once,
/// in order.
fn capture_sites(
    code: &[WideInstruction],
    also: impl Fn(&WideInstruction) -> bool,
) -> Vec<(u16, u16)> {
    let mut captures: Vec<(u16, u16)> = code
        .iter()
        .filter(|instruction| {
            instruction.op().traits().has(Traits::CAPTURE_STORE) || also(instruction)
        })
        .map(|instruction| (instruction.capture_depth(), instruction.capture_slot()))
        .collect();
    captures.sort_unstable();
    captures.dedup();
    captures
}

/// The home past the frame's locals where the analysis keeps what the capture of `instruction` last read or wrote in
/// this activation (`Val::Top` where a call since may have written it): a read forwards it, so what a comparison
/// proved of the value read (an index below a length) holds at the next read of the same capture.
pub(super) fn capture_home(cx: &Context<'_>, instruction: WideInstruction) -> Option<usize> {
    let at = cx.bodies.captures(cx.function).iter().position(|capture| {
        *capture == (instruction.capture_depth(), instruction.capture_slot())
    })?;
    Some(cx.registers + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals) + at)
}

/// The value a capture reads: what the environment of the function `depth` frames out holds in `slot`, joined
/// over every store to it. A value the build holds whole (a closure, a text) is the same in every activation; any
/// other makes each environment on the way a record its closures share (`Facts::boxed`).
pub(super) fn capture(
    cx: &Context<'_>,
    pc: usize,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(Val::Unset);
    };
    let mut value = captured(cx.facts, *frame, instruction);
    // A read before this activation stores the capture it stores later (a lazy initialization, `x == null && (x =
    // ...)`) of a `var` its own scope never assigns may see the slot before any store: its `undefined`, which a
    // pointer slot's zeroed word reads as (`environment_record`). A Number slot's zeroed word is no `undefined`, and
    // reads as the stores' kind.
    if first_read_of_stored(cx, pc, instruction) && !assigned_in_scope(cx, *frame, instruction) {
        let absent = value.join(&Val::Undefined);
        if !absent.may_be_absent() {
            value = absent;
        }
    }
    if matches!(value, Val::Method(_) | Val::Top) {
        return Err(format!("a capture of {value:?}"));
    }
    if read_boxes(&value) {
        facts.box_scopes(&scopes);
    }
    // What this activation last read or wrote there, where no call since may have changed it and the slot holds it
    // in the same form: a store widens its word to the slot's (`slot_widen`), which the read then holds.
    let Some(home) = capture_home(cx, instruction) else {
        return Ok(value);
    };
    let value = match state.get(home) {
        Some(known)
            if !matches!(known, Val::Top | Val::Unset)
                && known.held_rank() == value.held_rank() =>
        {
            known.clone()
        }
        _ => value,
    };
    if let Some(slot) = state.get_mut(home) {
        *slot = value.clone();
    }
    Ok(value)
}

/// Whether the capture read `instruction` at `pc` comes before every store of its capture in this function's code,
/// which stores it later: the first read of an activation, which no store of its own has filled yet.
fn first_read_of_stored(cx: &Context<'_>, pc: usize, instruction: WideInstruction) -> bool {
    let capture = (instruction.capture_depth(), instruction.capture_slot());
    let stores = |stored: &WideInstruction| {
        stored.op().traits().has(Traits::CAPTURE_STORE)
            && (stored.capture_depth(), stored.capture_slot()) == capture
    };
    let code = cx.bodies.code(cx.function);
    !code[..pc].iter().any(stores) && code[pc..].iter().any(stores)
}

/// Whether the function `frame` that declares the capture of `instruction` stores its slot itself.
fn assigned_in_scope(cx: &Context<'_>, frame: u32, instruction: WideInstruction) -> bool {
    let slot = instruction.capture_slot();
    cx.bodies.code(frame).iter().any(|stored| {
        let traits = stored.op().traits();
        traits.has(Traits::ENV_LOCAL_ACCESS)
            && traits.has(Traits::STORES_LOCAL_SLOT)
            && u32::from(quench_runtime::staged::window_slot(stored.imm())) == u32::from(slot)
    })
}

/// What the environment `frame` holds in the slot the capture of `instruction` names, joined over every store to it.
pub(super) fn captured(facts: &Facts, frame: u32, instruction: WideInstruction) -> Val {
    facts
        .env
        .get(frame as usize)
        .and_then(|locals| locals.get(usize::from(instruction.capture_slot())))
        .cloned()
        .unwrap_or(Val::Unset)
}

/// Whether a capture read of `value` makes each environment on its way a shared record: it is a value, and not one
/// the build holds whole.
pub(super) fn read_boxes(value: &Val) -> bool {
    !value.whole() && *value != Val::Unset
}

/// Joins a capture store's value into the slot of the environment `depth` frames out, which every environment
/// on the way keeps in a record its closures share (`Facts::boxed`).
pub(super) fn store_capture(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("a capture store of a union's method".into());
    }
    if let Some(home) = capture_home(cx, instruction) {
        super::kinds::unbind(state, home);
        state[home] = value.clone();
    }
    let scopes = scopes(cx.facts, cx.function, instruction.capture_depth());
    let Some(frame) = scopes.last() else {
        return Ok(());
    };
    facts.store_env(*frame, usize::from(instruction.capture_slot()), &value);
    facts.box_scopes(&scopes);
    Ok(())
}

/// Forgets what this activation read of its captures (`capture_home`), as a call may write them.
fn forget_captures(cx: &Context<'_>, state: &mut [Val]) {
    let start =
        cx.registers + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals);
    let end = field_homes(cx);
    for home in start..end.min(state.len()) {
        super::kinds::unbind(state, home);
        state[home] = Val::Top;
    }
}

/// A call or construction leaves this activation: what it wrote of `this` is published first (`publish`), as the
/// callee may read it, and what it knew of its captures and `this`'s fields is what the heap holds after it.
pub(super) fn called_out(cx: &Context<'_>, state: &mut [Val], facts: &mut Facts) {
    // A call may pop any array a `pop` shrinks (`Facts::popped`): no bound of one holds past it.
    for kind in state.iter_mut() {
        let holder = match kind {
            Val::Below(bound, _) | Val::Length(bound) if facts.popped.contains(&bound.site) => {
                bound.holder
            }
            _ => continue,
        };
        super::kinds::unbind(std::slice::from_mut(kind), usize::from(holder));
    }
    publish(cx, state, facts);
    forget_captures(cx, state);
    let Some(class) = this_class(cx) else {
        return;
    };
    for (at, atom) in cx.bodies.this_fields(cx.function).iter().enumerate() {
        super::kinds::unbind(state, field_homes(cx) + 2 * at);
        if let Some(home) = state.get_mut(field_homes(cx) + 2 * at) {
            *home = facts
                .field(class, *atom)
                .map_or(Val::Unset, |(_, kind)| kind.clone());
        }
    }
}

/// The fields of `this` that `code` reads or writes by name, sorted: each has two homes past the captures'
/// (`this_home`).
pub(super) fn this_fields(code: &[WideInstruction]) -> Vec<u32> {
    let mut atoms: Vec<u32> = code
        .iter()
        .filter_map(|instruction| this_atom(*instruction))
        .collect();
    atoms.sort_unstable();
    atoms.dedup();
    atoms
}

/// The field lookup carried by `instruction` when its opcode has `ImmediateRole::FieldLookup`.
pub(super) fn field_lookup_if_role(
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::FieldLookup> {
    (instruction.op().immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup)
        .then(|| instruction.field_lookup())
        .flatten()
}

/// The field of `this` that `instruction` reads or writes by name.
pub(super) fn this_atom(instruction: WideInstruction) -> Option<u32> {
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        return written_object(instruction)
            .is_none()
            .then(|| instruction.atom_index());
    }
    match field_lookup_if_role(instruction)? {
        quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }
            if base == quench_runtime::bytecode::FieldBase::THIS =>
        {
            Some(atom)
        }
        _ => None,
    }
}

/// The class of the object this activation runs on, whose fields it keeps in its homes (`this_home`).
fn this_class(cx: &Context<'_>) -> Option<u32> {
    match cx.this {
        Val::Object(class) => Some(*class),
        _ => None,
    }
}

/// The first home past the captures' (`capture_home`).
fn field_homes(cx: &Context<'_>) -> usize {
    cx.registers
        + usize::from(cx.program.function(cx.bodies.origin(cx.function)).locals)
        + cx.bodies.captures(cx.function).len()
}

/// The home where the analysis keeps what field `atom` of `this` holds in this activation: at entry and after a call,
/// the heap's kind of the field; after a store, the value stored. The home after it says whether this activation
/// stored the field since it last published it (`Val::Bool(true)`), or not (`Val::Unset`). A store through `this` is
/// published (joined into the heap's field) only where another can read it, at a call, a return, or a read of the
/// field through another reference (`publish`), so a value the activation overwrites first (a counter past its
/// bound before the wrap) is no value of the heap's.
pub(super) fn this_home(cx: &Context<'_>, atom: u32) -> Option<usize> {
    this_class(cx)?;
    let at = cx
        .bodies
        .this_fields(cx.function)
        .iter()
        .position(|field| *field == atom)?;
    Some(field_homes(cx) + 2 * at)
}

/// The homes of `this`'s fields a function's entry starts with: each field's kind in the heap, not yet stored.
pub(super) fn entry_fields(facts: &Facts, this: &Val, fields: &[u32]) -> Vec<Val> {
    let Val::Object(class) = this else {
        return Vec::new();
    };
    fields
        .iter()
        .flat_map(|atom| {
            let kind = facts
                .field(*class, *atom)
                .map_or(Val::Unset, |(_, kind)| kind.clone());
            [kind, Val::Unset]
        })
        .collect()
}

/// Joins what this activation stored of `this`'s fields since it last published them into the heap's fields.
pub(super) fn publish(cx: &Context<'_>, state: &mut [Val], facts: &mut Facts) {
    let Some(class) = this_class(cx) else {
        return;
    };
    let start = field_homes(cx);
    for (at, atom) in cx.bodies.this_fields(cx.function).iter().enumerate() {
        let home = start + 2 * at;
        if state.get(home + 1) == Some(&Val::Bool(true)) {
            facts.store_field(class, *atom, &state[home]);
            state[home + 1] = Val::Unset;
        }
    }
}

/// The value a read of field `atom` of `this` defines, `heap` the field's kind in the heap: what the activation
/// keeps in the field's home where both are int32s (one word representation, the narrower range), else the heap's.
pub(super) fn forwarded(cx: &Context<'_>, state: &mut [Val], atom: u32, heap: Val) -> Val {
    let Some(home) = this_home(cx, atom) else {
        return heap;
    };
    let int32 = |kind: &Val| {
        kind.rank() == Some(super::kinds::RANK_INT32) && !matches!(kind, Val::Wrapped(_))
    };
    match state.get(home) {
        Some(kept) if int32(kept) && int32(&heap) => kept.clone(),
        // A home that holds nothing yet (an entry before the heap knows the field) learns the heap's kind; one that
        // holds a store keeps it, for its publication.
        Some(Val::Unset) => {
            state[home] = heap.clone();
            heap
        }
        _ => heap,
    }
}

/// Records the `length` holes of `new Array(length)` at `site`, each `undefined` until a store fills it
/// (`Facts::sized`, `Facts::arrays`).
fn sized_holes(facts: &mut Facts, site: (u32, u32), length: usize) -> Result<(), String> {
    if !facts.sized.contains(&(site, length)) {
        facts.sized.push((site, length));
    }
    let elements = match facts.arrays.iter_mut().find(|(at, _)| *at == site) {
        Some((_, elements)) => elements,
        None => {
            facts.arrays.push((site, Vec::new()));
            &mut facts.arrays.last_mut().ok_or("no array")?.1
        }
    };
    elements.resize(length.max(elements.len()), Val::Unset);
    for element in elements.iter_mut() {
        *element = element.join(&Val::Undefined);
    }
    Ok(())
}

/// The object a construction of a known closure builds; the construction calls the closure
/// with the object as its `this`.
pub(super) fn construct(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
    (calls, facts): (&mut Vec<Call>, &mut Facts),
) -> Result<Val, String> {
    let ConstructArguments::Registers(window) = instruction.construct_arguments() else {
        return Err("a construction with spread arguments".into());
    };
    // A plain closure's construction site can take a copy of its constructor, as its call site can (`ops::call`).
    let (class, site) = match register(state, instruction.register_b())? {
        Val::Closure(class) => (class, Some((cx.function, pc as u32))),
        Val::Bound(class) => (class, None),
        // `new Date()`: a Date of the time the clock edge reads (`lower::Edge::TimeValue`).
        Val::Constructor(Intrinsic::Date) if window.count == 0 => return Ok(Val::Date),
        // `new Array()` and `new Object()` are the literals `[]` and `{}` of the construction's site.
        Val::Constructor(Intrinsic::Array) if window.count == 0 => {
            return Ok(Val::Array(cx.function, pc as u32));
        }
        // `new Array(n)` of an int32 `n` the build knows is a literal of `n` holes, each `undefined` until a store
        // fills it: a fixed count of words, as `[,,]`'s.
        Val::Constructor(Intrinsic::Array) if window.count == 1 => {
            let site = (cx.function, pc as u32);
            match register(state, window.base)? {
                Val::Int(range) if range.min == range.max && range.min >= 0 => {
                    sized_holes(facts, site, range.min as usize)?;
                }
                // An n the build bounds but does not know: a growing array of n holes, whose record takes n at run
                // time (`heap_emit::construct`); one that may be negative checks it is not, the run restarting as the
                // engine's where it is (whose RangeError it raises).
                Val::Int(range) if range.min >= 0 || assume() => facts.push(site, &Val::Undefined),
                // A Number n is checked an int32 as well (`Emitter::constructed_length`).
                Val::Number | Val::Real(..) | Val::Integer(_) if assume() => {
                    facts.push(site, &Val::Undefined)
                }
                Val::Unset => return Ok(Val::Unset),
                other => return Err(format!("new Array of {other:?}")),
            }
            return Ok(Val::Array(site.0, site.1));
        }
        Val::Constructor(intrinsic) if ERRORS.contains(&intrinsic) => {
            return failure(state, window)
        }
        Val::Constructor(Intrinsic::Object) if window.count == 0 => {
            return cx
                .bodies
                .literal_class(cx.function, pc)
                .map(Val::Object)
                .ok_or_else(|| "an object construction at no site".into());
        }
        // A constructor no round has solved yet: its object follows in a later round.
        Val::Unset => return Ok(Val::Unset),
        callee => return Err(format!("a construction of {callee:?}")),
    };
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    // The object is the class of the copy that runs (`Bodies::callee`): each copy's stores make its own layout.
    let body = cx.bodies.callee(cx.function, pc, class);
    seed_defaults(facts, cx.bodies.origin(body), body);
    calls.push((body, arguments, Val::Object(body), site));
    Ok(Val::Object(body))
}

/// The error constructors whose record the residual builds (`Emitter::failure`).
pub(super) const ERRORS: [Intrinsic; 3] = [
    Intrinsic::Error,
    Intrinsic::TypeError,
    Intrinsic::RangeError,
];

/// `new Error(message)`, and `Error(message)`, which constructs as `new` does (ECMA-262 §20.5.1.1): an error record
/// whose message is the message's text (`Emitter::failure`).
pub(super) fn failure(state: &[Val], window: RegisterWindow) -> Result<Val, String> {
    match (window.count, register(state, window.base)) {
        (0, _) => Ok(Val::Failure),
        (1, Ok(Val::Unset)) => Ok(Val::Unset),
        (1, Ok(message)) if super::ops::printable(&message).is_ok() => Ok(Val::Failure),
        (_, message) => Err(format!("an error of the message {message:?}")),
    }
}

/// A copy's object starts with the fields its prototype holds `null` for, as its original's do (`Facts::defaults`).
fn seed_defaults(facts: &mut Facts, origin: usize, copy: u32) {
    if origin == copy as usize {
        return;
    }
    let atoms = facts.defaults.get(origin).cloned().unwrap_or_default();
    for atom in atoms {
        facts.store_field(copy, atom, &Val::Null);
    }
}

/// The object a field store writes: `this` or a register, which must be an object.
pub(super) fn store_target(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    match written_object(instruction) {
        Some(object) => register(state, object),
        None => Ok(cx.this.clone()),
    }
}

/// The register of the object a named field write writes, `None` for `this`: a store with no receiver register
/// writes `this`; a definition's object, as a store's, is field B's register.
pub(super) fn written_object(
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::Register> {
    match (
        instruction.op().field_store(),
        instruction.field_store_register(),
    ) {
        (Some(_), None) => None,
        _ => Some(instruction.register_b()),
    }
}

/// The shape site and value registers of an object literal of keys (`{a: x, b: y}`), in key order.
pub(super) fn object_literal(instruction: WideInstruction) -> Option<(usize, Vec<u16>)> {
    match quench_runtime::staged::Allocation::decode(instruction, &[])?.1 {
        quench_runtime::staged::Allocation::ObjectPair {
            site,
            first,
            second,
        } => Some((site as usize, vec![first, second])),
        quench_runtime::staged::Allocation::ObjectLiteral { site, window } => Some((
            site as usize,
            (0..window.count).map(|at| window.base + at).collect(),
        )),
        _ => None,
    }
}

/// An object literal of keys: an object of its site's class (`Bodies::literal_class`), each key a field its
/// value joins, as a construction's stores would, but a default a callee overwrites first (`Bodies::overwritten`).
pub(super) fn define_literal(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let (site, values) = object_literal(instruction).ok_or("no object literal")?;
    let atoms = cx
        .program
        .object_site_atoms(site)
        .ok_or("an object literal of no shape")?;
    let class = cx
        .bodies
        .literal_class(cx.function, pc)
        .ok_or("an object literal at no site")?;
    for (atom, value) in atoms
        .iter()
        .zip(&values)
        .filter(|(atom, _)| !cx.bodies.overwritten(cx.function, site, **atom))
    {
        let value = register(state, *value)?;
        if matches!(value, Val::Method(_)) {
            return Err("a literal of a union's method".into());
        }
        facts.store_field(class, *atom, &value);
    }
    Ok(Val::Object(class))
}

/// Joins a field store's value into its class's field.
pub(super) fn store_field(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    let atom = instruction.atom_index();
    if !matches!(value, Val::Method(_)) {
        if let Some(home) = this_home(cx, atom) {
            // The store ends the bounds that held to the field's last value.
            super::kinds::unbind(state, home);
            // A store through `this` is the field's value from here on, published where another can read it.
            if this_atom(instruction).is_some() {
                state[home] = value;
                state[home + 1] = Val::Bool(true);
                return Ok(());
            }
            // A store through another reference may be to `this`: the field holds either.
            state[home] = state[home].join(&value);
        }
    }
    match store_target(cx, state, instruction)? {
        _ if matches!(value, Val::Method(_)) => return Err("a store of a union's method".into()),
        Val::Object(class) => facts.store_field(class, instruction.atom_index(), &value),
        // A maybe-null object's store, as its read, faults on the first page where it is null (its fields lie
        // under `NULL_FAULT_BYTES`), and that fault is the TypeError: no test.
        Val::Ref(class) | Val::Nullish(Some(class)) if cx.facts.size(class) < NULL_FAULT_BYTES => {
            facts.store_field(class, instruction.atom_index(), &value)
        }
        Val::Union(classes, _) => {
            super::union::store_field(facts, &classes.get(), instruction.atom_index(), &value)
        }
        Val::Prototype(class) if matches!(value, Val::Closure(_) | Val::Unset) => {
            facts.store_method(facts.prototype(class), instruction.atom_index(), &value)
        }
        // A prototype's `null` is the field's start in every object of the class (`Facts::defaults`).
        Val::Prototype(class) if value == Val::Null => {
            let atom = instruction.atom_index();
            facts.store_field(class, atom, &value);
            if let Some(defaults) = facts.defaults.get_mut(class as usize) {
                if !defaults.contains(&atom) {
                    defaults.push(atom);
                }
            }
        }
        // A replaced prototype: the next link of its class's chain (`Facts::protos`).
        Val::Closure(class)
            if cx.program.atoms.get(instruction.atom_index() as usize) == Some("prototype") =>
        {
            facts.store_prototype(class, &value)?
        }
        target @ (Val::Closure(_) | Val::Math | Val::Constructor(_)) => {
            if let Some(record) = facts.record(&target) {
                facts.store_static(record, instruction.atom_index(), &value)
            }
        }
        Val::Unset | Val::Null | Val::Nullish(None) => {}
        other => return Err(format!("a field store to {other:?}")),
    }
    Ok(())
}

/// The kind of field `atom` of a non-null object `base`; nothing yet where the base is null
/// or unknown so far, which a later round's join may make an object (the code reads no field
/// of a base the solved kinds leave null).
pub(super) fn load_field(cx: &Context<'_>, base: &Val, atom: u32) -> Result<Val, String> {
    match base {
        // A method the class's prototype holds, which no field of the object shadows: the closure, Static.
        Val::Object(class) | Val::Ref(class) | Val::Nullish(Some(class))
            if cx.facts.method(*class, atom).is_some() =>
        {
            match cx.facts.field(*class, atom) {
                None => Ok(cx.facts.method(*class, atom).cloned().unwrap_or(Val::Unset)),
                Some(_) => Err(format!(
                    "the field {:?} that shadows a method",
                    cx.program.atoms.get(atom as usize)
                )),
            }
        }
        // A null object faults on its first page (fields lie under `NULL_FAULT_BYTES`): the
        // hardware checks it at the edge, so the read emits no test.
        Val::Object(class) | Val::Ref(class) | Val::Nullish(Some(class))
            if cx.facts.size(*class) < NULL_FAULT_BYTES =>
        {
            Ok(match cx.facts.field(*class, atom) {
                Some((_, kind)) => kind.clone(),
                // A non-null object's field no store writes, once every store is joined, and that neither a link of its
                // prototype chain (`inherited`) nor `Object.prototype` holds: absent, so `undefined` (no load; a
                // maybe-null object's read keeps its fault).
                None if cx.facts.settled()
                    && matches!(base, Val::Object(_))
                    && cx.facts.inherited(*class, atom).is_none()
                    && cx.program.atoms.get(atom as usize).is_some_and(|name| {
                        !quench_runtime::vm::native_rows::object_prototype_has(name)
                    }) =>
                {
                    Val::Undefined
                }
                None => Val::Unset,
            })
        }
        Val::Union(classes, _) => super::union::load_field(
            cx.facts,
            &classes.get(),
            atom,
            cx.program.atoms.get(atom as usize),
        )
        .map_err(|reason| {
            format!(
                "{reason} {:?} {classes:?}",
                cx.program.atoms.get(atom as usize)
            )
        }),
        // A union of growing arrays' length is any member's record's length word, an int32 at least 0 (no bound of one
        // member's length holds for another's, so it is not a `Length`).
        Val::Arrays(sites) => match cx.program.atoms.get(atom as usize) {
            Some("length") => {
                super::union::union_site(cx.facts, &sites.get())?;
                Ok(Val::Int(
                    IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
                ))
            }
            name => Err(format!("the field {name:?} of a union of arrays")),
        },
        // An array literal's length, and its `push`, a Static method of the array.
        Val::Array(function, pc) => match cx.program.atoms.get(atom as usize) {
            Some("length") => Ok(Val::Length(super::kinds::Bound {
                site: (*function, *pc),
                holder: super::kinds::UNHELD,
            })),
            Some("push") => Ok(Val::Push((*function, *pc))),
            Some("pop") => Ok(Val::Pop((*function, *pc))),
            Some("join") => Ok(Val::Join((*function, *pc))),
            name => Err(format!("the field {name:?} of an array")),
        },
        // `undefined`'s word is 0 as `null`'s is (`Homes::read`): its field read faults the same.
        Val::Null | Val::Undefined | Val::Nullish(None) | Val::Unset => Ok(Val::Unset),
        other => Err(format!("a field of {other:?}, which may be null")),
    }
}

/// Joins a `DefineArrayElement`'s value into its array literal's element.
pub(super) fn define_element(
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("an element of a union's method".into());
    }
    let Val::Array(function, pc) = register(state, instruction.register_b())? else {
        return Err("an element of no array literal".into());
    };
    // A literal that grows is built empty and its elements pushed in order (`grow_literal` keeps one of no holes).
    if facts.grown((function, pc)).is_some() {
        facts.push((function, pc), &pushed_kind(&value)?);
        return Ok(());
    }
    let index = instruction.imm() as usize;
    let elements = match facts
        .arrays
        .iter_mut()
        .find(|(site, _)| *site == (function, pc))
    {
        Some((_, elements)) => elements,
        None => {
            facts.arrays.push(((function, pc), Vec::new()));
            &mut facts.arrays.last_mut().ok_or("no array")?.1
        }
    };
    if elements.len() <= index {
        elements.resize(index + 1, Val::Unset);
    }
    elements[index] = elements[index].join(&value);
    Ok(())
}

/// The kind a growing array holds a value of kind `value` as: a string as its string value's word (`Val::Str`); a
/// number, `undefined` or a pointer as itself.
pub(super) fn pushed_kind(value: &Val) -> Result<Val, String> {
    match value {
        value if value.string() || value.held_bytes() => Ok(Val::Str),
        value if value.numeric_or_undefined() || value.is_pointer() || *value == Val::Unset => {
            Ok(value.clone())
        }
        value => Err(format!("a growing array of {value:?}")),
    }
}

/// Makes the array literal at `site`, of `length` elements, a growing array: its elements, which leave no hole, become
/// the values it is built with by pushes (`define_element`).
fn grow_literal(facts: &mut Facts, site: (u32, u32), length: usize) -> Result<(), String> {
    let at = facts.arrays.iter().position(|(at, _)| *at == site);
    let elements = at.map(|at| facts.arrays.remove(at).1).unwrap_or_default();
    if elements.len() != length || elements.contains(&Val::Unset) {
        return Err(format!("a literal of holes at {site:?} past its end"));
    }
    facts.stored.retain(|at| *at != site);
    for element in &elements {
        facts.push(site, &pushed_kind(element)?);
    }
    Ok(())
}

/// Joins a `SetIndex`'s value into each element of its array literal the key may name: the key's fact bounds it
/// into the literal (an int32 range at or above 0 whose largest is below the literal's length, or an index a
/// comparison bounded below its length), so the store replaces a present element and never adds one.
pub(super) fn store_element(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    rels: &LeTable,
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("an element store of a union's method".into());
    }
    let (site, shared) = match register(state, instruction.register_b())? {
        Val::Array(function, pc) => ((function, pc), false),
        Val::Arrays(sites) => (super::union::union_site(facts, &sites.get())?, true),
        // A base no round has solved yet stores nothing so far.
        Val::Unset => return Ok(()),
        other => return Err(format!("an element store into {other:?}")),
    };
    let array = super::kinds::Bound {
        site,
        holder: super::ops::holder(cx, pc, instruction.register_b()),
    };
    // A store into a growing array (or a literal of no elements, which a store grows as a push does) joins its value
    // into the array's values; at a key no comparison bounded below its length, it may land past the end, whose edge
    // grows the array with holes (`Edge::ArrayReserve`), each `undefined`.
    let empty = facts.element(site, 0).is_none() && !facts.sized.iter().any(|(at, _)| *at == site);
    if facts.grown(site).is_some() || empty {
        let key = instruction.register_c();
        let past = match register(state, key)? {
            Val::Unset => return Ok(()),
            _ if !shared && trails::in_bounds(state, rels, key, array) => false,
            Val::Int(range) | Val::Integer(range) if range.min >= 0 => true,
            // A key that may be negative or no int32, where the run has an exact fallback, is checked where it is
            // stored (`Emitter::element_grow`).
            kind if kind.rank().is_some() && assume() => true,
            other => {
                return Err(format!(
                    "an element store into a growing array at {other:?}"
                ));
            }
        };
        let value = pushed_kind(&value)?;
        facts.push(site, &value);
        if past {
            facts.push(site, &Val::Undefined);
        }
        return Ok(());
    }
    // This round's facts: a `new Array(n)` the same round constructs is already sized there.
    let length =
        literal_length(cx.bodies, facts, site).ok_or("an element store into no literal")?;
    let key = instruction.register_c();
    let (low, high) = match register(state, key)? {
        Val::Unset => return Ok(()),
        kind if trails::in_bounds(state, rels, key, array) => {
            let range = kind.range().ok_or("a bounded index of no range")?;
            (range.min.max(0) as usize, length.saturating_sub(1))
        }
        Val::Int(range) if range.min >= 0 && (range.max as i64) < length as i64 => {
            (range.min as usize, range.max as usize)
        }
        // A key past the literal, where the run has an exact fallback, makes it a growing array; the store then
        // joins its values (`grow_literal`).
        other if !shared && other.rank().is_some() && assume() => {
            grow_literal(facts, site, length)?;
            return store_element(cx, (pc, state), rels, instruction, facts);
        }
        other => {
            return Err(format!(
                "an element store at {other:?}, not bounded into its literal"
            ));
        }
    };
    if !facts.stored.contains(&site) {
        facts.stored.push(site);
    }
    let elements = match facts.arrays.iter_mut().find(|(at, _)| *at == site) {
        Some((_, elements)) => elements,
        None => {
            facts.arrays.push((site, Vec::new()));
            &mut facts.arrays.last_mut().ok_or("no array")?.1
        }
    };
    if elements.len() < length {
        elements.resize(length, Val::Unset);
    }
    for element in &mut elements[low..=high] {
        *element = element.join(&value);
    }
    Ok(())
}

/// Joins the elements of the constant array `MakeConstArray` builds at `pc` into its site's elements: element `index`
/// is the kind of program constant `constant + index` (`kinds::constant`), a boolean as its byte. A push-grown array
/// keeps no literal's elements, as `define_element` refuses.
pub(super) fn define_constants(
    cx: &Context<'_>,
    pc: usize,
    (constant, count): (u32, u16),
    facts: &mut Facts,
) -> Result<(), String> {
    let site = (cx.function, pc as u32);
    if facts.grown(site).is_some() {
        return Err("an element of an array literal a push grows".into());
    }
    let count = usize::from(count);
    let elements = match facts.arrays.iter_mut().find(|(at, _)| *at == site) {
        Some((_, elements)) => elements,
        None => {
            facts.arrays.push((site, Vec::new()));
            &mut facts.arrays.last_mut().ok_or("no array")?.1
        }
    };
    if elements.len() < count {
        elements.resize(count, Val::Unset);
    }
    for (index, element) in elements.iter_mut().take(count).enumerate() {
        let kind = match super::kinds::constant(cx.program, constant as usize + index) {
            Val::Bool(_) => Val::Boolean,
            kind => kind,
        };
        *element = element.join(&kind);
    }
    Ok(())
}

/// The count of words of the array literal or construction at `site`: a literal's elements, `new Array()`'s none,
/// `new Array(n)`'s `n` holes (`Facts::sized`).
pub(super) fn literal_length(
    bodies: &super::bodies::Bodies,
    facts: &Facts,
    site: (u32, u32),
) -> Option<usize> {
    if let Some((_, length)) = facts.sized.iter().find(|(at, _)| *at == site) {
        return Some(*length);
    }
    let built = bodies.code(site.0).get(site.1 as usize)?;
    if built.op().immediate_layout()
        == quench_runtime::bytecode::ImmediateLayout::ConstructCountAndFlags
    {
        return Some(0);
    }
    match quench_runtime::staged::Allocation::decode(*built, &[])? {
        (_, quench_runtime::staged::Allocation::Array { length, .. }) => Some(length as usize),
        (_, quench_runtime::staged::Allocation::ConstArray { count, .. }) => {
            Some(usize::from(count))
        }
        _ => None,
    }
}

/// Whether an indexed store writes the array literal at `site` after its definitions (`Facts::stored`).
impl Facts {
    pub(super) fn stored(&self, site: (u32, u32)) -> bool {
        self.stored.contains(&site)
    }

    /// Whether every array the literal at `site` builds is one value: no store, push or pop changes its words after
    /// its definitions, and no comparison reads its identity. One read-only record is then each of them
    /// (`Emitter::constant_array`): the program cannot tell it from a copy per evaluation.
    pub(super) fn shared(&self, site: (u32, u32)) -> bool {
        !self.stored(site)
            && self.grown(site).is_none()
            && !self.popped.contains(&site)
            && !self.compared.contains(&site)
    }
}

/// Records each array literal whose identity the binary operator (or the branch on one, `compare_jump`) `instruction`
/// reads (`Facts::compared`).
pub(super) fn observe_identity(
    cx: &super::kinds::Context<'_>,
    state: &[Val],
    (instruction, compare_jump): (WideInstruction, bool),
    facts: &mut Facts,
) -> Result<(), String> {
    if !compare_jump && !quench_runtime::staged::meaning_facts::is_binary_instruction(instruction) {
        return Ok(());
    }
    for operand in [instruction.operand_b(), instruction.operand_c()] {
        if let Val::Array(function, pc) = super::kinds::operand(cx, state, operand)? {
            if !facts.compared.contains(&(function, pc)) {
                facts.compared.push((function, pc));
            }
        }
    }
    Ok(())
}

/// The rank of the equalities a comparison of pointers keeps (an object's identity, or null); `None` for another.
pub(super) fn pointer_rank(operator: u32, left: &Val, right: &Val) -> Option<u8> {
    let equality = [
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ]
    .iter()
    .any(|op| *op as u32 == operator);
    // `undefined` and `null` are words apart, which a loose equality reads as one (`register_emit::UNDEFINED_WORD`).
    let word = |kind: &Val| kind.is_pointer() || *kind == Val::Undefined;
    // A closure set that may be absent holds `null` and `undefined` alike, as 0: a strict equality of it with a value
    // that may be absent too cannot tell them apart, so it declines.
    let absent_set = |kind: &Val| matches!(kind, Val::Closures(_, true));
    let maybe_absent = |kind: &Val| {
        matches!(
            kind,
            Val::Null | Val::Undefined | Val::Nullish(_) | Val::Ref(_) | Val::Union(_, true)
        ) || absent_set(kind)
    };
    let strict = operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32;
    let blurred = strict
        && (absent_set(left) || absent_set(right))
        && maybe_absent(left)
        && maybe_absent(right);
    (equality && word(left) && word(right) && !blurred).then_some(super::kinds::RANK_POINTER)
}

/// `state` as the successor of `instruction` sees it, `taken` the branch where a comparison
/// jump's comparison fails: a test of a maybe-null object against null narrows it to the
/// object on the branch where it is not null, and to null on the other; `None` where the test
/// already decides that the branch is never taken (a null on its not-null branch, an object on
/// its null branch).
// Why: matches the JumpBinaryFalse opcode and reads its operator to narrow the state on a comparison.
// Delete by: a compare-jump narrowing on the staged row (staged/compare.rs) should supply the operator facts, with no opcode test here.
pub(super) fn narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return truthiness_narrowed(cx, state, (pc, instruction), taken);
    }
    if !quench_runtime::staged::meaning_residual::is_jump_binary_false_opcode(instruction) {
        return Some(Cow::Borrowed(state));
    }
    comparison_narrowed(cx, state, (pc, instruction), taken)
}

/// `state` on the edge `taken` of a truthiness branch the register's kind does not decide: a maybe-null word is an
/// address where it is truthy and `null` where not, so each edge narrows it (`Val::truth`).
fn truthiness_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    // A truthiness branch the register's kind decides follows its one edge (`Val::truth`).
    let traits = instruction.op().traits();
    let kind = register(state, instruction.register_a()).ok();
    let Some(truth) = kind.as_ref().and_then(Val::truth) else {
        return Some(maybe_null_narrowed(
            cx,
            state,
            (pc, instruction),
            taken,
            kind,
        ));
    };
    if (truth == traits.has(Traits::JUMPS_ON_TRUE)) != taken {
        return None;
    }
    Some(Cow::Borrowed(state))
}

/// `state` on an edge `taken` where the truthiness of a maybe-null register (`kind`) is unknown: the register, and the
/// local it was loaded from (`ops::loaded_local`), take the kind of their truthy or `null` edge.
fn maybe_null_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
    kind: Option<Val>,
) -> Cow<'s, [Val]> {
    let truthy = instruction.op().traits().has(Traits::JUMPS_ON_TRUE) == taken;
    let narrow = match (kind, truthy) {
        (Some(Val::Ref(_)), false) => Val::Null,
        (Some(Val::Ref(class) | Val::Nullish(Some(class))), true) => Val::Object(class),
        // A closure set that may be absent is not a closure on its falsy edge, where `undefined` may still be it.
        (Some(Val::Closures(functions, true)), true) => Val::Closures(functions, false),
        // A probe that holds: the method, read from the string the word holds.
        (Some(Val::StringProbe(method)), true) => {
            let state = match super::ops::probed_word(cx, pc, instruction.register_a()) {
                Some(word) => with_kind(Cow::Borrowed(state), word, Val::Str),
                None => Cow::Borrowed(state),
            };
            return with_kind(state, usize::from(instruction.register_a()), Val::Closure(method));
        }
        (Some(kind), _) => kind,
        (None, _) => return Cow::Borrowed(state),
    };
    let state = match super::ops::loaded_local(cx, pc, instruction.register_a()) {
        Some(home) => with_kind(Cow::Borrowed(state), home, narrow.clone()),
        None => Cow::Borrowed(state),
    };
    with_kind(state, usize::from(instruction.register_a()), narrow)
}

/// `state` on the edge `taken` of a comparison jump: `None` where the test decides that edge is never taken, else the
/// operands narrowed to the kinds that edge leaves them (a maybe-null object against null).
fn comparison_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    let operator = instruction.binary_operator_field();
    let kind_of = |side| operand(cx, state, side).unwrap_or(Val::Top);
    let (left, right) = (
        kind_of(instruction.operand_b()),
        kind_of(instruction.operand_c()),
    );
    // A comparison the kinds decide takes its one edge: the jump is taken where the comparison is false.
    if let Some(holds) = super::ops::decided(cx.facts, operator, &left, &right) {
        return (holds != taken).then_some(Cow::Borrowed(state));
    }
    // The edge where an object test holds keeps the classes it holds for (`instance::held`).
    if let Some(held) = super::instance::held(cx.facts, operator, &left, &right) {
        let mut state = Cow::Borrowed(state);
        if !taken {
            let register = instruction.operand_b().register_index()?;
            super::ops::set_narrowed(cx, pc, state.to_mut(), register, held);
        }
        return Some(state);
    }
    let unequal = operator == B::Inequality as u32 || operator == B::StrictInequality as u32;
    let equal = operator == B::Equality as u32 || operator == B::StrictEquality as u32;
    if !unequal && !equal {
        return Some(Cow::Borrowed(state));
    }
    let not_null = (unequal && !taken) || (equal && taken);
    // A strict test against `null` leaves `undefined` on its not-null edge (`register_emit::UNDEFINED_WORD`).
    let loose = operator == B::Equality as u32 || operator == B::Inequality as u32;
    let sides = [instruction.operand_b(), instruction.operand_c()];
    null_narrowed(
        cx,
        pc,
        Cow::Borrowed(state),
        (&sides, &[left, right]),
        (not_null, loose),
    )
}

/// `state` with each operand a `null` is compared with narrowed on the edge where it is `null` or not (`not_null`),
/// `None` where the test decides that the edge is never taken.
fn null_narrowed<'s>(
    cx: &Context<'_>,
    pc: usize,
    mut state: Cow<'s, [Val]>,
    (sides, kinds): (&[Operand; 2], &[Val; 2]),
    (not_null, loose): (bool, bool),
) -> Option<Cow<'s, [Val]>> {
    for (at, side) in sides.iter().enumerate() {
        if kinds[1 - at] != Val::Null {
            continue;
        }
        match (&kinds[at], not_null) {
            // A loose test against `null` leaves a closure set's absent word only where it holds a closure.
            (Val::Closures(functions, true), true) if loose => {
                let closures = Val::Closures(functions.clone(), false);
                let register = side.register_index()?;
                super::ops::set_narrowed(cx, pc, state.to_mut(), register, closures);
            }
            // A loose test against `null` leaves a string that may be absent only where it is a string.
            (Val::NullishStr, true) if loose => {
                let register = side.register_index()?;
                super::ops::set_narrowed(cx, pc, state.to_mut(), register, Val::Str);
            }
            // A loose test against `null` leaves an int32-or-absent value only where it holds its int32.
            (Val::Optional(range, _), true) if loose => {
                let register = side.register_index()?;
                super::ops::set_narrowed(cx, pc, state.to_mut(), register, Val::Int(*range));
            }
            (Val::Null, true) | (Val::Object(_), false) => return None,
            (Val::Undefined, not_null) if not_null == loose => return None,
            (Val::Nullish(Some(class)), true) if loose => {
                state = with_kind(
                    state,
                    usize::from(side.register_index()?),
                    Val::Object(*class),
                );
            }
            (Val::Ref(class), _) => {
                let kind = if not_null {
                    Val::Object(*class)
                } else {
                    Val::Null
                };
                state = with_kind(state, usize::from(side.register_index()?), kind);
            }
            _ => {}
        }
    }
    Some(state)
}

/// `state` with `slot` holding `kind`: borrowed where it already does, else an owned copy that holds it.
fn with_kind<'s>(state: Cow<'s, [Val]>, slot: usize, kind: Val) -> Cow<'s, [Val]> {
    if state[slot] == kind {
        return state;
    }
    let mut owned = state.into_owned();
    owned[slot] = kind;
    Cow::Owned(owned)
}
