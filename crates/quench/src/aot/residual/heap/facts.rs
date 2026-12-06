//! The facts the heap holds of a residual program: each class's fields, methods and prototype, each array literal's
//! elements and growth, and each closure's own fields, joined over every store the analysis sees.
use super::super::kinds::Val;
use super::super::ops;
use super::FIELD_BYTES;
use super::keys::InternedKeys;
use quench_runtime::bitset::BitSet;

/// What the analysis knows of the heap, joined over a round's stores.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::aot::residual) struct Facts {
    /// The program's atoms of the keys the residual reads by name (`InternedKeys`).
    pub(in crate::aot::residual) keys: InternedKeys,
    /// The function whose frame made each closure (`MakeClosure`), whose environment its
    /// captures read.
    pub(in crate::aot::residual) parents: Vec<Option<u32>>,
    /// Each function's environment locals, joined over every store to them.
    pub(in crate::aot::residual) env: Vec<Vec<Val>>,
    /// Each class's fields: their atoms, in the order of the first store, and their kinds.
    pub(in crate::aot::residual) classes: Vec<Vec<(u32, Val)>>,
    /// Each class's methods, stored on its prototype: atom and closure, joined over every store
    /// (two closures for one atom join to `Top`, which no call reads).
    pub(in crate::aot::residual) methods: Vec<Vec<(u32, Val)>>,
    /// Each class's prototype where the program replaced it (`C.prototype = v`), by class, joined over every such
    /// store: an object of another class, whose class's prototype chain is the next link
    /// (`inheritsFrom`'s `new Inheriter()`), or another class's prototype, which it then is (an alias). `Unset` keeps
    /// the prototype the constructor was made with, whose next link is `Object.prototype`. The entry past every class
    /// is `Object.prototype`'s, whose methods are those the program stores there (`object_prototype`).
    pub(in crate::aot::residual) protos: Vec<Val>,
    /// Each class whose prototype two replacements set to different objects: one closure the maker makes per call
    /// (`Class.create`'s), whose calls the analysis then copies per site so each makes a class of its own
    /// (`kinds::group_sites`).
    pub(in crate::aot::residual) clashed: Vec<u32>,
    /// Each class's fields its prototype holds `null` for (`C.prototype.f = null`): a field of the class whose
    /// every object starts with `null` there, which its construction writes, until its own store shadows it.
    pub(in crate::aot::residual) defaults: Vec<Vec<u32>>,
    /// Each array literal's elements by its site (function, pc), joined over every definition.
    pub(in crate::aot::residual) arrays: Vec<((u32, u32), Vec<Val>)>,
    /// Each closure's own fields (`C.x = v` on a function the build knows whole), by function: their atoms, in
    /// the order of the first store, and their kinds joined over every store. A field whose kind is a value the
    /// build holds whole folds; any other is a word of the closure's static record (`Emitter::statics`).
    pub(in crate::aot::residual) statics: Vec<Vec<(u32, Val)>>,
    /// Each array literal a `push` grows, by its site (function, pc), and the kind joined over every value pushed:
    /// its words are a record of its length, its values' address and their capacity (`GROWN_*`), the values a word
    /// each, which the push edge grows.
    pub(in crate::aot::residual) grown: Vec<((u32, u32), Val)>,
    /// Each growing array a `pop` shrinks, by its site: its length may fall, so no comparison bounds an index below
    /// it for a later read (`ops::bounded`), and a read tests its key against the length word.
    pub(in crate::aot::residual) popped: Vec<(u32, u32)>,
    /// Each array literal an indexed store (`SetIndex`) writes after its definitions, by its site: its elements
    /// are joined over those stores too, so no read keeps one in a variable (`Emitter::element_key`).
    pub(in crate::aot::residual) stored: Vec<(u32, u32)>,
    /// Each array literal a comparison reads the identity of, by its site (`observe_identity`): its arrays stay apart.
    pub(in crate::aot::residual) compared: Vec<(u32, u32)>,
    /// Each `new Array(n)` of an `n` the build knows, by its site: `n`, the count of words its holes take
    /// (`literal_length`).
    pub(in crate::aot::residual) sized: Vec<((u32, u32), usize)>,
    /// Per function, whether its environment is a record its closures share: a capture reads a slot of it that
    /// differs between activations, or writes one. The entry's (the module body's, which runs once) is a static
    /// record; any other function's is allocated at its entry, and a closure it makes holds its address
    /// (`Val::Bound`).
    pub(in crate::aot::residual) boxed: BitSet,
    /// The entry function, the module body.
    pub(in crate::aot::residual) entry: u32,
    /// Whether the stores have settled: a round reached the fixpoint with every store the program makes joined, so a
    /// field no store writes is absent from its class, and an object's read of it is `undefined` (`load_field`).
    pub(in crate::aot::residual) settled: bool,
}

impl Facts {
    /// The facts of a program of `functions` functions and `classes` classes (`Bodies::classes`), before any store.
    pub(in crate::aot::residual) fn new(
        functions: usize,
        classes: usize,
        entry: u32,
        keys: InternedKeys,
    ) -> Self {
        Self {
            keys,
            parents: vec![None; functions],
            env: vec![Vec::new(); functions],
            classes: vec![Vec::new(); classes],
            methods: vec![Vec::new(); classes + 1],
            protos: vec![Val::Unset; classes + 1],
            clashed: Vec::new(),
            defaults: vec![Vec::new(); classes],
            arrays: Vec::new(),
            statics: vec![Vec::new(); functions + ops::INTRINSICS.len() + 1],
            grown: Vec::new(),
            stored: Vec::new(),
            compared: Vec::new(),
            popped: Vec::new(),
            sized: Vec::new(),
            boxed: BitSet::new(functions),
            entry,
            settled: false,
        }
    }

    /// Visits every kind the heap holds: environment locals, fields, methods, elements, statics, pushed values.
    pub(in crate::aot::residual) fn each_kind(&self, visit: &mut impl FnMut(&Val)) {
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

    /// Joins `value` into environment local `slot` of `function`.
    pub(in crate::aot::residual) fn store_env(&mut self, function: u32, slot: usize, value: &Val) {
        let Some(locals) = self.env.get_mut(function as usize) else {
            return;
        };
        if locals.len() <= slot {
            locals.resize(slot + 1, Val::Unset);
        }
        locals[slot] = locals[slot].join(value);
    }

    /// Joins `value` into field `atom` of `class`, which gains the field at its end. A concatenation is stored as the
    /// string value it makes (`Val::as_word`, `Emitter::converted_store`).
    pub(in crate::aot::residual) fn store_field(&mut self, class: u32, atom: u32, value: &Val) {
        let Some(fields) = self.classes.get_mut(class as usize) else {
            return;
        };
        let value = &value.as_word();
        match fields.iter_mut().find(|(field, _)| *field == atom) {
            Some((_, kind)) => *kind = kind.join(value),
            None => fields.push((atom, value.clone())),
        }
    }

    /// Joins `value` into own field `atom` of closure `function`, which gains the field at its end.
    pub(super) fn store_static(&mut self, function: u32, atom: u32, value: &Val) {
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
    pub(in crate::aot::residual) fn record(&self, value: &Val) -> Option<u32> {
        match value {
            Val::Closure(function) => Some(*function),
            Val::Math => Some(self.statics.len() as u32 - 1),
            // Each intrinsic constructor's record is past the functions', before `Math`'s, in `ops::INTRINSICS` order.
            Val::Constructor(intrinsic) => ops::INTRINSICS
                .iter()
                .position(|(_, at)| at == intrinsic)
                .map(|at| (self.statics.len() - 1 - ops::INTRINSICS.len() + at) as u32),
            _ => None,
        }
    }

    /// The index and kind of own field `atom` of closure `function`.
    pub(in crate::aot::residual) fn static_field(
        &self,
        function: u32,
        atom: u32,
    ) -> Option<(usize, &Val)> {
        self.statics
            .get(function as usize)?
            .iter()
            .enumerate()
            .find(|(_, (field, _))| *field == atom)
            .map(|(at, (_, kind))| (at, kind))
    }

    /// Joins `value` into method `atom` of `class`'s prototype.
    pub(super) fn store_method(&mut self, class: u32, atom: u32, value: &Val) {
        let Some(methods) = self.methods.get_mut(class as usize) else {
            return;
        };
        match methods.iter_mut().find(|(method, _)| *method == atom) {
            Some((_, kind)) => *kind = kind.join(value),
            None => methods.push((atom, value.clone())),
        }
    }

    /// The closure method `atom` of `class` is, where its prototype chain holds one: its prototype's own methods, then
    /// each next link's (`protos`), ending at `Object.prototype`'s. A link that is an object (a prototype replaced by
    /// a literal, `C.prototype = { m: function () {} }`) holds its own fields first: a closure there is the method.
    pub(in crate::aot::residual) fn method(&self, class: u32, atom: u32) -> Option<&Val> {
        self.find_link(class, |at, object| {
            let own = object
                .then(|| self.field(at, atom))
                .flatten()
                .map(|(_, kind)| kind);
            own.filter(|kind| matches!(kind, Val::Closure(_)))
                .or_else(|| {
                    self.methods
                        .get(at as usize)?
                        .iter()
                        .find(|(method, _)| *method == atom)
                        .map(|(_, kind)| kind)
                })
        })
    }

    /// Whether a link of `class`'s prototype chain holds field `atom` (`field`), which an object of `class` reads.
    pub(in crate::aot::residual) fn inherits_field(&self, class: u32, atom: u32) -> bool {
        self.find_link(class, |at, _| self.field(at, atom))
            .is_some()
    }

    /// The first link of `class`'s prototype chain `find` answers for: each link is a prototype (`prototype`), then the
    /// next link (`protos`), ending at `Object.prototype`'s. `find` learns whether the link is an object (another
    /// link's replacement), whose own fields it holds. A chain is at most every class long.
    fn find_link<T>(&self, class: u32, find: impl Fn(u32, bool) -> Option<T>) -> Option<T> {
        let (mut at, mut object) = (class, false);
        for _ in 0..self.methods.len() {
            at = self.prototype(at);
            if let Some(found) = find(at, object) {
                return Some(found);
            }
            (at, object) = match self.protos.get(at as usize)? {
                _ if at == self.object_prototype() => return None,
                Val::Object(next) => (*next, true),
                _ => (self.object_prototype(), false),
            };
        }
        None
    }

    /// The class whose prototype `class`'s prototype is: its own, or the one its replacement aliases.
    pub(in crate::aot::residual) fn prototype(&self, class: u32) -> u32 {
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
    pub(in crate::aot::residual) fn object_prototype(&self) -> u32 {
        self.methods.len() as u32 - 1
    }

    /// Joins a replacement of `class`'s prototype (`C.prototype = value`): an object, or another class's prototype.
    pub(super) fn store_prototype(&mut self, class: u32, value: &Val) -> Result<(), String> {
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
            self.boxed.checked_insert(*scope as usize);
        }
    }

    /// Whether `function` allocates its environment record at its entry (boxed, and not the entry's static one).
    pub(in crate::aot::residual) fn records(&self, function: u32) -> bool {
        function != self.entry && self.boxed.contains(function as usize)
    }

    /// Whether a closure of `function` holds its maker's environment record (`Val::Bound`): its maker records one.
    pub(in crate::aot::residual) fn bound(&self, function: u32) -> bool {
        self.parents
            .get(function as usize)
            .copied()
            .flatten()
            .is_some_and(|maker| self.records(maker))
    }

    /// Joins `value` into the values the array literal at `site` grows by.
    pub(in crate::aot::residual) fn push(&mut self, site: (u32, u32), value: &Val) {
        match self.grown.iter_mut().find(|(at, _)| *at == site) {
            Some((_, kind)) => *kind = kind.join(value),
            None => self.grown.push((site, value.clone())),
        }
    }

    /// The kind of every value the array literal at `site` grows by, where a `push` grows it.
    pub(in crate::aot::residual) fn grown(&self, site: (u32, u32)) -> Option<&Val> {
        self.grown
            .iter()
            .find(|(at, _)| *at == site)
            .map(|(_, kind)| kind)
    }

    /// Sets the kind of every value the growing array at `site` holds (`union::link_arrays`).
    pub(in crate::aot::residual) fn set_grown(&mut self, site: (u32, u32), kind: &Val) {
        if let Some((_, value)) = self.grown.iter_mut().find(|(at, _)| *at == site) {
            *value = kind.clone();
        }
    }

    /// The kind of every value of the array literal at `site`: those a push grows it by, or its elements joined.
    pub(in crate::aot::residual) fn values(&self, site: (u32, u32)) -> Val {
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

    /// The elements of the array literal at `site`, which gains an empty entry at its first use.
    pub(super) fn elements_of(&mut self, site: (u32, u32)) -> &mut Vec<Val> {
        let at = match self.arrays.iter().position(|(at, _)| *at == site) {
            Some(at) => at,
            None => {
                self.arrays.push((site, Vec::new()));
                self.arrays.len() - 1
            }
        };
        &mut self.arrays[at].1
    }

    /// The kind of element `index` of the array literal built at `site`.
    pub(in crate::aot::residual) fn element(&self, site: (u32, u32), index: usize) -> Option<&Val> {
        self.arrays.iter().find(|(at, _)| *at == site)?.1.get(index)
    }

    /// The index and kind of field `atom` of `class`.
    pub(in crate::aot::residual) fn field(&self, class: u32, atom: u32) -> Option<(usize, &Val)> {
        self.classes
            .get(class as usize)?
            .iter()
            .enumerate()
            .find(|(_, (field, _))| *field == atom)
            .map(|(at, (_, kind))| (at, kind))
    }

    /// The bytes of an object of `class`.
    pub(in crate::aot::residual) fn size(&self, class: u32) -> usize {
        self.classes.get(class as usize).map_or(0, Vec::len).max(1) * FIELD_BYTES
    }

    /// Whether an indexed store writes the array literal at `site` after its definitions (`Facts::stored`).
    pub(in crate::aot::residual) fn stored(&self, site: (u32, u32)) -> bool {
        self.stored.contains(&site)
    }

    /// Whether every array the literal at `site` builds is one value: no store, push or pop changes its words after
    /// its definitions, and no comparison reads its identity. One read-only record is then each of them
    /// (`Emitter::constant_array`): the program cannot tell it from a copy per evaluation.
    pub(in crate::aot::residual) fn shared(&self, site: (u32, u32)) -> bool {
        !self.stored(site)
            && self.grown(site).is_none()
            && !self.popped.contains(&site)
            && !self.compared.contains(&site)
    }
}

/// Each specialized copy of a constructor shares its origin's prototype (`protos`): its methods are the origin's, while
/// its fields are its own (`construct`). A closure a copy makes keeps its own prototype, as its own replacement joins.
pub(in crate::aot::residual) fn share_prototypes(
    facts: &mut Facts,
    origins: impl Iterator<Item = (usize, usize)>,
) {
    for (function, origin) in origins.filter(|(function, origin)| function != origin) {
        if let Some(proto) = facts.protos.get_mut(function) {
            *proto = Val::Prototype(origin as u32);
        }
    }
}
