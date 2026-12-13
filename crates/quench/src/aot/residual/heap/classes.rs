//! The classes of the heap: each class's fields, methods and prototype chain as the stores of the program join
//! them, and the lookups that read them (`Facts::method`, `Facts::inherited`, `Facts::field`).
use super::super::kinds::{Intrinsic, Val};
use super::*;
use quench_runtime::typed_ir::IntRange;

impl Facts {
    /// Joins `value` into field `atom` of `class`, which gains the field at its end. A concatenation is stored as the
    /// string value it makes (`Val::as_word`, `Emitter::converted_store`).
    pub(in crate::aot::residual) fn store_field(&mut self, class: u32, atom: u32, value: &Val) {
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
        *joined = match joined.join(value, &self.run.lattice) {
            Val::Integer(range)
                if held_integer(&self.run, range, self.checked.contains(&field)) =>
            {
                if !self.checked.contains(&field) {
                    self.checked.push(field);
                }
                Val::Int(IntRange::FULL)
            }
            kind => kind,
        };
    }

    /// Joins `value` into own field `atom` of closure `function`, which gains the field at its end.
    pub(in crate::aot::residual) fn store_static(&mut self, function: u32, atom: u32, value: &Val) {
        let Some(fields) = self.statics.get_mut(function as usize) else {
            return;
        };
        match fields.iter_mut().find(|(field, _)| *field == atom) {
            Some((_, kind)) => *kind = kind.join(value, &self.run.lattice),
            None => fields.push((atom, *value)),
        }
    }

    /// The static record of a value the build holds whole whose own fields the program stores: a closure's (its
    /// function index), an intrinsic constructor's, or `Math`'s (the one past every other).
    pub(in crate::aot::residual) fn record(&self, value: &Val) -> Option<u32> {
        match value {
            Val::Closure(function) => Some(*function),
            Val::Math => Some(self.statics.len() as u32 - 1),
            // Each intrinsic constructor's record is past the functions', before `Math`'s, in `ops::INTRINSICS` order.
            Val::Constructor(intrinsic) => super::super::ops::INTRINSICS
                .iter()
                .position(|(_, at)| at == intrinsic)
                .map(|at| {
                    (self.statics.len() - 1 - super::super::ops::INTRINSICS.len() + at) as u32
                }),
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
    pub(in crate::aot::residual) fn store_method(&mut self, class: u32, atom: u32, value: &Val) {
        let Some(methods) = self.methods.get_mut(class as usize) else {
            return;
        };
        match methods.iter_mut().find(|(method, _)| *method == atom) {
            Some((_, kind)) => *kind = kind.join(value, &self.run.lattice),
            None => methods.push((atom, *value)),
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
    pub(in crate::aot::residual) fn find_link<T>(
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
    pub(in crate::aot::residual) fn replacing_classes(&self) -> quench_runtime::bitset::BitSet {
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

    /// The index among the prototypes of intrinsic constructor `intrinsic`'s (`PROTOTYPED`), before `Object.prototype`'s,
    /// its chain's next link.
    pub(in crate::aot::residual) fn intrinsic_prototype(
        &self,
        intrinsic: Intrinsic,
    ) -> Option<u32> {
        let at = PROTOTYPED
            .iter()
            .position(|prototyped| *prototyped == intrinsic)?;
        Some(self.object_prototype() - (PROTOTYPED.len() - at) as u32)
    }

    /// Joins a replacement of `class`'s prototype (`C.prototype = value`): an object, or another class's prototype.
    pub(in crate::aot::residual) fn store_prototype(
        &mut self,
        class: u32,
        value: &Val,
    ) -> Result<(), String> {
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
        let joined = proto.join(value, &self.run.lattice);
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
        super::super::reuse::note(|reads| {
            reads.class((
                class,
                found.map_or(super::super::reuse::LAYOUT, |(at, _)| at as u32 + 1),
            ))
        });
        found
    }

    /// The bytes of an object of `class`.
    pub(in crate::aot::residual) fn size(&self, class: u32) -> usize {
        super::super::reuse::note(|reads| reads.class((class, super::super::reuse::LAYOUT)));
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
