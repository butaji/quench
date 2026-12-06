//! The class, method and prototype facts of the heap (`Facts`): the fields and methods a store
//! joins into a class, the prototype chain a read walks, and the fields each closure and
//! intrinsic constructor holds as its own.
use super::*;

impl Facts {
    /// The facts of a program of `functions` functions and `classes` classes (`Bodies::classes`), before any store.
    pub(in crate::aot::residual) fn new(functions: usize, classes: usize, entry: u32) -> Self {
        Self {
            parents: vec![None; functions],
            env: vec![Vec::new(); functions],
            classes: vec![Vec::new(); classes],
            methods: vec![Vec::new(); classes + 1],
            protos: vec![Val::Unset; classes + 1],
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
            Val::Constructor(intrinsic) => super::ops::INTRINSICS
                .iter()
                .position(|(_, at)| at == intrinsic)
                .map(|at| (self.statics.len() - 1 - super::ops::INTRINSICS.len() + at) as u32),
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

    /// The closure method `atom` of `class` is, where the first link of its prototype chain holding `atom`
    /// (`inherited`) holds one closure: its prototype's own methods, then each next link's (`protos`), ending at
    /// `Object.prototype`'s. A link that is an object (a prototype replaced by a literal, `C.prototype = { m: function
    /// () {} }`) holds its own fields first, which answer whatever their kind: a later link's method is not read past
    /// them.
    pub(in crate::aot::residual) fn method(&self, class: u32, atom: u32) -> Option<&Val> {
        self.inherited(class, atom)
            .filter(|kind| matches!(kind, Val::Closure(_)))
    }

    /// What an object of `class` that holds no own field `atom` reads: the first link of its prototype chain that holds
    /// it, as a field of a replacing object or a method.
    pub(in crate::aot::residual) fn inherited(&self, class: u32, atom: u32) -> Option<&Val> {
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
    pub(in crate::aot::residual) fn inherits_field(&self, class: u32, atom: u32) -> bool {
        self.find_link(class, |at, object| self.field(object.unwrap_or(at), atom))
            .is_some()
    }

    /// The first link of `class`'s prototype chain `find` answers for: each link is a prototype (`prototype`), then the
    /// next link (`protos`), ending at `Object.prototype`'s. `find` learns the class of the object the link is (another
    /// link's replacement), whose own fields it holds: that class itself, a copy's apart from its original's, whose
    /// prototype the link's `prototype` aliases. A chain is at most every class long.
    fn find_link<T>(&self, class: u32, find: impl Fn(u32, Option<u32>) -> Option<T>) -> Option<T> {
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

    /// Whether objects of `class` replace the prototypes of two classes or more: one layout would join the fields
    /// each replacement holds of its own, so each construction of `class` takes a copy (`kinds::group_sites`).
    pub(in crate::aot::residual) fn replaces_prototypes(&self, class: u32) -> bool {
        self.protos
            .iter()
            .filter(|proto| **proto == Val::Object(class))
            .nth(1)
            .is_some()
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

    /// The index and kind of field `atom` of `class`: a read of that field, or of the layout where it has none.
    pub(in crate::aot::residual) fn field(&self, class: u32, atom: u32) -> Option<(usize, &Val)> {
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
    pub(in crate::aot::residual) fn settled(&self) -> bool {
        super::reuse::note(|reads| reads.settled = true);
        self.settled
    }

    /// The bytes of an object of `class`.
    pub(in crate::aot::residual) fn size(&self, class: u32) -> usize {
        super::reuse::note(|reads| reads.class((class, super::reuse::LAYOUT)));
        self.classes.get(class as usize).map_or(0, Vec::len).max(1) * FIELD_BYTES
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
