//! The abstract realm: the objects a holder's rows install on (`vm::native_rows`) as sites of
//! the solve, each with its own cells (a program may extend `Object.prototype`), its rows' natives
//! and `Math`'s constants as members, and the chain each kind of site goes on along: a plain
//! object's to `Object.prototype`, a function's to `Function.prototype`, an array's to the realm's
//! own.

use crate::bytecode::Atom;
use super::abstract_frame::{Slot, constant_word};
use super::abstract_objects::{Position, undefined};
use super::abstract_stage::{Abstract, Site};
use super::abstract_word::AbstractWord;
use super::abstract_errors::error_native;
use super::error_class::ErrorClass;
use super::{Allocation, Constant};
use crate::heap::{Native, TYPED_ARRAYS, TypedArrayKind};
use crate::typed_ir::{Lattice, Type};
use crate::vm::native_rows::{
    GLOBAL_HOLDERS, Global, Holder, MATH_CONSTANTS, Made, holder_native, object_prototype_has,
};
use crate::{Value, ValueType};

/// Where a chain goes past a site that links nowhere itself: on to a realm object (`Object.prototype`
/// for a plain object, `Function.prototype` for a function, the realm's own for an array), to its
/// end (past `Object.prototype`), or to a realm prototype the solve does not model (a regexp's, a
/// template's), whose every atom reads any value.
pub(super) enum Parent {
    Realm(Holder),
    End,
    Opaque,
}

pub(super) fn parent_of(allocation: Allocation, position: Position) -> Parent {
    match position {
        Position::Intrinsic(Holder::ObjectPrototype) => Parent::End,
        // The view and backing prototypes are outside the ordinary object chain.
        Position::View(..) | Position::Backing(_) => Parent::Opaque,
        Position::Intrinsic(Holder::Uint8ArrayConstructor | Holder::Uint8ArrayPrototype) => Parent::Opaque,
        Position::Intrinsic(holder) if function_holder(holder) => Parent::Realm(Holder::FunctionPrototype),
        Position::Intrinsic(_) | Position::Construction(..) | Position::Prototype(_) => {
            Parent::Realm(Holder::ObjectPrototype)
        }
        // The intervening %TypedArray% constructor owns inherited methods.
        Position::Native(native) if native.is_typed_array_kind_constructor() => Parent::Opaque,
        Position::Native(_) => Parent::Realm(Holder::FunctionPrototype),
        Position::Allocation { .. }
        | Position::Chunk { .. }
        | Position::Arguments { .. }
        | Position::Installed { .. }
        | Position::Rest { .. }
        | Position::Host { .. } => match allocation {
            Allocation::Closure { .. } => Parent::Realm(Holder::FunctionPrototype),
            Allocation::Empty | Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. } => {
                Parent::Realm(Holder::ObjectPrototype)
            }
            Allocation::Array { .. } | Allocation::ArrayOf { .. } | Allocation::ConstArray { .. } => {
                Parent::Realm(Holder::ArrayPrototype)
            }
            Allocation::RegExp { .. }
            | Allocation::Template { .. }
            | Allocation::Concat { .. } => Parent::Opaque,
        },
    }
}

/// Whether a site's records are functions: a closure's, a native's, a realm constructor.
fn function_site(allocation: Allocation, position: Position) -> bool {
    match position {
        Position::Native(_) => true,
        Position::Intrinsic(holder) => function_holder(holder),
        Position::Allocation { .. } |
        Position::View(..) | Position::Backing(_) |
        Position::Construction { .. } |
        Position::Chunk { .. } |
        Position::Prototype { .. } |
        Position::Arguments { .. } |
        Position::Installed { .. } |
        Position::Rest { .. } |
        Position::Host { .. } => matches!(allocation, Allocation::Closure { .. }),
    }
}

/// Whether a holder is a constructor the realm binds, whose chain goes on at `Function.prototype`.
fn function_holder(holder: Holder) -> bool {
    matches!(holder.global(), Some(Global::Constructor(..)))
}

pub(super) fn constant_slot(number: Value) -> Slot {
    let (value, ty) = constant_word(Constant::untyped(number));
    Slot { value, ty }
}

impl Abstract {
    /// What a read of `atom` finds past `site`'s own cells where it links nowhere itself: what the
    /// realm gives the site (`realm_own`), else what its realm parent reads; past
    /// `Object.prototype`, `undefined`, or any value for a property it holds that no row states.
    #[cold]
    pub(super) fn chain_end(
        &mut self,
        site: Site,
        (position, allocation): (Position, Allocation),
        atom: Atom,
        seen: &mut Vec<Site>,
        stored: &[super::abstract_bindings::Stored],
    ) -> Slot {
        if self.typed_table(site) {
            return undefined();
        }
        let name = self
            .objects
            .names
            .get(atom.index())
            .cloned()
            .unwrap_or_default();
        if let Position::View(_, _, native, _) = position {
            return self.view_geometry(site, native, &name).unwrap_or(Slot::ANY);
        }
        if let Some(own) = self.realm_own(site, (position, allocation), (atom, &name)) {
            return own;
        }
        match parent_of(allocation, position) {
            Parent::Realm(holder) => {
                let parent = self.holder_site(holder);
                self.site_load(parent, atom, seen, stored)
            }
            Parent::End if object_prototype_has(&name) => Slot::ANY,
            Parent::End => undefined(),
            Parent::Opaque => Slot::ANY,
        }
    }

    /// What the realm makes a property of `site` before its chain goes on: a host object's own, a
    /// closure's prototype object, an array's length, a function's name and length, and a realm
    /// object's own.
    #[cold]
    fn realm_own(
        &mut self,
        site: Site,
        (position, allocation): (Position, Allocation),
        (atom, name): (Atom, &str),
    ) -> Option<Slot> {
        if let Position::Host(object) = position
            && let Some(own) = self.host_own(object, atom, name)
        {
            return Some(own);
        }
        let prototype = atom == self.objects.prototype;
        if prototype
            && let (Allocation::Closure { .. }, Position::Allocation(..)) = (allocation, position)
        {
            return Some(self.closure_prototype(site));
        }
        let array = matches!(
            parent_of(allocation, position),
            Parent::Realm(Holder::ArrayPrototype)
        );
        if array && atom == self.objects.length {
            return Some(Slot {
                ty: Type::NUMBER,
                ..Slot::ANY
            });
        }
        if function_site(allocation, position) && matches!(name, "name" | "length") {
            return Some(Slot::ANY);
        }
        self.intrinsic_own(position, prototype, name)
    }

    fn intrinsic_own(&mut self, position: Position, prototype: bool, name: &str) -> Option<Slot> {
        if prototype && self.view_kind(position).is_some() {
            self.expose_view_prototype();
        }
        // Uint8Array has additional native rows on its own holders.
        let kind = match position {
            Position::Intrinsic(Holder::Uint8ArrayConstructor | Holder::Uint8ArrayPrototype) => {
                TypedArrayKind::Uint8
            }
            Position::Native(native) => TypedArrayKind::of_constructor(native)?,
            Position::Intrinsic(holder) => return self.holder_own(holder, (prototype, name)),
            Position::Allocation { .. } |
            Position::View(..) | Position::Backing(_) |
            Position::Construction { .. } |
            Position::Chunk { .. } |
            Position::Prototype { .. } |
            Position::Arguments { .. } |
            Position::Installed { .. } |
            Position::Rest { .. } |
            Position::Host { .. } => return None,
        };
        let (key, width) = crate::vm::typed_array_install::element_width(kind);
        if key == name {
            return Some(constant_slot(width));
        }
        match position {
            Position::Intrinsic(holder) => self.holder_own(holder, (prototype, name)),
            Position::Allocation { .. } |
            Position::View(..) | Position::Backing(_) |
            Position::Construction { .. } |
            Position::Chunk { .. } |
            Position::Prototype { .. } |
            Position::Native { .. } |
            Position::Arguments { .. } |
            Position::Installed { .. } |
            Position::Rest { .. } |
            Position::Host { .. } => None,
        }
    }

    /// The prototype object the functions of closure site `site` carry until a store replaces it.
    fn closure_prototype(&mut self, site: Site) -> Slot {
        let object = self.site_at(Position::Prototype(site), Allocation::Empty);
        let value = self.record_of(object, AbstractWord::TOP);
        Slot {
            value,
            ty: Type::language(ValueType::Object),
        }
    }

    /// What realm object `holder` holds as `name`: its row's function, a `Math` constant, a
    /// constructor's prototype object.
    #[cold]
    fn holder_own(&mut self, holder: Holder, (prototype, name): (bool, &str)) -> Option<Slot> {
        if let Some(native) = holder_native(holder, name) {
            return Some(self.native_value(native));
        }
        let constant = MATH_CONSTANTS
            .iter()
            .find(|(constant, _)| *constant == name);
        if let (Holder::Math, Some((_, value))) = (holder, constant) {
            return Some(constant_slot(Value::number(*value)));
        }
        match holder.global() {
            Some(Global::Constructor(Some(object), _)) if prototype => {
                Some(self.holder_object(object))
            }
            Some(Global::Constructor(None, _)) if prototype => Some(Slot::ANY),
            None |
            Some(Global::Namespace { .. }) |
            Some(Global::Constructor { .. }) => None,
        }
    }

    /// The site of the realm object `holder`'s rows install on.
    pub(super) fn holder_site(&mut self, holder: Holder) -> Site {
        self.site_at(Position::Intrinsic(holder), Allocation::Empty)
    }

    /// The realm object `holder` as a value.
    fn holder_object(&mut self, holder: Holder) -> Slot {
        let site = self.holder_site(holder);
        let value = self.record_of(site, AbstractWord::TOP);
        let ty = match function_holder(holder) {
            true => Type::language(ValueType::Function),
            false => Type::language(ValueType::Object),
        };
        Slot { value, ty }
    }

    /// The function value of realm native `native`.
    fn native_value(&mut self, native: Native) -> Slot {
        let site = self.site_at(Position::Native(native), Allocation::Empty);
        let value = self.record_of(site, AbstractWord::TOP);
        Slot {
            value,
            ty: Type::language(ValueType::Function),
        }
    }

    /// The realm object global `atom` names, if the realm binds a holder there, else the host
    /// object it names (`abstract_host`).
    #[cold]
    pub(super) fn realm_global(&mut self, atom: Atom) -> Option<Slot> {
        let name = self.objects.names.get(atom.index())?.clone();
        if self.bare.is_some() {
            return self.host_global(&name);
        }
        let Some(&(_, holder, _)) = GLOBAL_HOLDERS.iter().find(|(global, ..)| *global == &*name)
        else {
            return match TYPED_ARRAYS.iter().find(|row| row.name == &*name) {
                Some(row) => Some(self.native_value(row.native)),
                None => match ErrorClass::named(&name) {
                    Some(class) => Some(self.native_value(error_native(class))),
                    None => self.host_global(&name),
                },
            };
        };
        Some(self.holder_object(holder))
    }

    /// The prototype allocated with one local closure. The identity stays
    /// with its owner, so a dynamic choice of objects cannot use this proof.
    fn prototype_and_owner(&self, slot: Slot) -> Option<(Site, Site)> {
        let &[site] = self.sites(slot.value) else { return None };
        let Position::Prototype(owner) = self.sites[site as usize].0 else { return None };
        (slot.ty == Type::language(ValueType::Object)).then_some((site, owner))
    }

    /// Class methods target either the constructor itself or its prototype.
    /// Keep the actual receiver as the cell key. Both must have one local
    /// allocation owner. Function metadata has separate VM semantics.
    fn method_owner(&self, target: Slot, atom: Atom) -> Option<Site> {
        if let Some((_, owner)) = self.prototype_and_owner(target) {
            return Some(owner);
        }
        let &[site] = self.sites(target.value) else { return None };
        super::abstract_program::closure(self, target)?;
        match &**self.objects.names.get(atom.index())? {
            "prototype" | "length" | "name" | "arguments" | "caller" => None,
            _ => Some(site),
        }
    }

    /// Install a method on its local receiver only when the ordinary
    /// descriptor and the closure are known. Accessors and dynamic keys
    /// can run guest code and must keep their full protocol.
    pub(super) fn define_method(
        &mut self,
        body: u32,
        target: Slot,
        key: Slot,
        descriptor: crate::api::DescriptorFields<Slot>,
    ) -> Option<()> {
        let atom = self.property_atom(key)?;
        let owner = self.method_owner(target, atom)?;
        let Position::Allocation(source, _) = self.sites[owner as usize].0 else { return None };
        if body != source || descriptor.writable != Some(true) {
            return None;
        }
        let method = descriptor.value?;
        super::abstract_program::closure(self, method)?;
        self.define(target, atom, method);
        Some(())
    }

    /// Any path that may have no address requires a representation proof
    /// before reading an existing word home. Mixed sites count here too.
    pub fn may_lack_address(&self, slot: Slot) -> bool {
        self.reachable_sites(slot.value).iter().any(|&site| {
            matches!(
                self.sites[site as usize].0,
                Position::Host(_) | Position::Prototype(_) | Position::Intrinsic(_) | Position::Native(_)
            )
        })
    }

    /// A realm holder or native held entirely by the solve.
    pub fn realm_held(&self, slot: Slot) -> bool {
        let &[site] = self.sites(slot.value) else { return false };
        let objects = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
        slot.ty.is_subtype(objects)
            && matches!(self.sites[site as usize].0, Position::Intrinsic(_) | Position::Native(_))
    }

    /// A prototype needs one exact owner before its storage can be elided.
    pub fn prototype_object(&self, slot: Slot) -> bool {
        self.prototype_and_owner(slot).is_some()
    }

    /// All field joins, including stores through unknown keys.
    pub fn cells_of(&self, site: Site) -> impl Iterator<Item = (Atom, Slot)> + '_ {
        self.objects.cells_of(site)
    }

    /// A prototype needs no storage if every field is held whole. Walk the
    /// graph once per proof. An edge to an unfinished site needs identity
    /// at runtime, while a shared, finished child needs no further work.
    pub fn prototype_held(&self, root: Slot, leaf: fn(&Self, Slot) -> bool) -> bool {
        let Some((root, _)) = self.prototype_and_owner(root) else { return false };
        let mut seen = crate::bitset::BitSet::default();
        let mut done = crate::bitset::BitSet::default();
        let mut work = smallvec::SmallVec::<[(Site, bool); 8]>::new();
        work.push((root, false));
        while let Some((site, exiting)) = work.pop() {
            let index = site as usize;
            if exiting {
                done.insert_growing(index);
            } else if !done.contains(index) {
                if !seen.insert_growing(index) {
                    return false;
                }
                work.push((site, true));
                for field in self.objects.fields(site).filter(|&value| !leaf(self, value)) {
                    let Some((child, _)) = self.prototype_and_owner(field) else { return false };
                    work.push((child, false));
                }
            }
        }
        true
    }

    /// The realm natives every site `callee` names is, where each is one.
    #[cold]
    pub fn natives(&self, callee: Slot) -> Option<Vec<Native>> {
        let sites = self.sites(callee.value);
        let natives: Vec<Native> = sites
            .iter()
            .filter_map(|&site| match self.sites[site as usize].0 {
                Position::Native(native) => Some(native),
                Position::Allocation { .. } |
                Position::View(..) | Position::Backing(_) |
                Position::Construction { .. } |
                Position::Chunk { .. } |
                Position::Prototype { .. } |
                Position::Intrinsic { .. } |
                Position::Arguments { .. } |
                Position::Installed { .. } |
                Position::Rest { .. } |
                Position::Host { .. } => None,
            })
            .collect();
        (!sites.is_empty() && natives.len() == sites.len()).then_some(natives)
    }

    /// What constructing `callee` makes where every site it names is a realm constructor whose
    /// construction runs no guest code, the same for each.
    #[cold]
    pub fn made(&self, callee: Slot) -> Option<Made> {
        let mut made =
            self.sites(callee.value)
                .iter()
                .map(|&site| match self.sites[site as usize].0 {
                    Position::Intrinsic(holder) => match holder.global() {
                        Some(Global::Constructor(_, made)) => Some(made),
                        None |
                        Some(Global::Namespace { .. }) => None,
                    },
                    Position::Allocation { .. } |
                    Position::View(..) | Position::Backing(_) |
                    Position::Construction { .. } |
                    Position::Chunk { .. } |
                    Position::Prototype { .. } |
                    Position::Native { .. } |
                    Position::Arguments { .. } |
                    Position::Installed { .. } |
                    Position::Rest { .. } |
                    Position::Host { .. } => None,
                });
        let first = made.next()??;
        (first != Made::Opaque && made.all(|other| other == Some(first))).then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prototype_sites_do_not_prove_presence() {
        let mut stage = Abstract::default();
        let root = stage.closure_prototype(0);
        let optional = root.join(&mut stage, undefined());
        assert_eq!(stage.sites(root.value), stage.sites(optional.value));
        assert!(stage.prototype_held(root, |_, _| false));
        assert!(!stage.prototype_held(optional, |_, _| false));
        let other = stage.closure_prototype(1);
        let mixed = root.join(&mut stage, other);
        assert!(!stage.prototype_held(mixed, |_, _| false));
        stage.define(root, 1, mixed);
        assert!(!stage.prototype_held(root, |_, _| false));
    }

    #[test]
    fn shared_prototypes_fold_until_a_field_closes_a_cycle() {
        let mut stage = Abstract::default();
        let [root, left, right, child] = [0, 1, 2, 3].map(|site| stage.closure_prototype(site));
        stage.define(root, 1, left);
        stage.define(root, 2, right);
        stage.define(left, 1, child);
        stage.define(right, 1, child);
        assert!(stage.prototype_held(root, |_, _| false));
        stage.define(child, 1, left);
        assert!(!stage.prototype_held(root, |_, _| false));
        assert!(!stage.prototype_held(left, |_, _| false));
    }

    #[test]
    fn prototype_proof_follows_deep_chains_and_checks_the_leaf() {
        let mut stage = Abstract::default();
        let root = stage.closure_prototype(0);
        let mut tail = root;
        for site in 1..4096 {
            let next = stage.closure_prototype(site);
            stage.define(tail, 1, next);
            tail = next;
        }
        stage.define(tail, 1, undefined());
        assert!(stage.prototype_held(root, |_, field| field == undefined()));
        assert!(!stage.prototype_held(root, |_, _| false));
        stage.define(tail, 2, tail);
        assert!(!stage.prototype_held(root, |_, field| field == undefined()));
    }
}
