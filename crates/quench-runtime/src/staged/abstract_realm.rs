//! The abstract realm: the objects a holder's rows install on (`vm::native_rows`) as sites of
//! the solve, each with its own cells (a program may extend `Object.prototype`), its rows' natives
//! and `Math`'s constants as members, and the chain each kind of site goes on along: a plain
//! object's to `Object.prototype`, a function's to `Function.prototype`, an array's to the realm's
//! own.

use super::abstract_frame::{Slot, constant_word};
use super::abstract_objects::{Position, undefined};
use super::abstract_stage::{Abstract, Site};
use super::abstract_word::AbstractWord;
use super::{Allocation, Constant};
use crate::heap::Native;
use crate::typed_ir::Type;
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
    match (allocation, position) {
        (_, Position::Intrinsic(Holder::ObjectPrototype)) => Parent::End,
        (_, Position::Intrinsic(holder)) if function_holder(holder) => {
            Parent::Realm(Holder::FunctionPrototype)
        }
        (_, Position::Intrinsic(_) | Position::Construction(..) | Position::Prototype(_)) => {
            Parent::Realm(Holder::ObjectPrototype)
        }
        (_, Position::Native(_)) | (Allocation::Closure { .. }, _) => {
            Parent::Realm(Holder::FunctionPrototype)
        }
        (
            Allocation::Empty | Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. },
            _,
        ) => Parent::Realm(Holder::ObjectPrototype),
        (
            Allocation::Array { .. } | Allocation::ArrayOf { .. } | Allocation::ConstArray { .. },
            _,
        ) => Parent::Realm(Holder::ArrayPrototype),
        _ => Parent::Opaque,
    }
}

/// Whether a site's records are functions: a closure's, a native's, a realm constructor.
fn function_site(allocation: Allocation, position: Position) -> bool {
    match position {
        Position::Native(_) => true,
        Position::Intrinsic(holder) => function_holder(holder),
        _ => matches!(allocation, Allocation::Closure { .. }),
    }
}

/// Whether a holder is a constructor the realm binds, whose chain goes on at `Function.prototype`.
fn function_holder(holder: Holder) -> bool {
    matches!(holder.global(), Some(Global::Constructor(..)))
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
        atom: u32,
        seen: &mut Vec<Site>,
    ) -> Slot {
        if self.typed_table(site) {
            return undefined();
        }
        let name = self
            .objects
            .names
            .get(atom as usize)
            .cloned()
            .unwrap_or_default();
        if let Some(own) = self.realm_own(site, (position, allocation), (atom, &name)) {
            return own;
        }
        match parent_of(allocation, position) {
            Parent::Realm(holder) => {
                let parent = self.holder_site(holder);
                self.site_load(parent, atom, seen)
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
        (atom, name): (u32, &str),
    ) -> Option<Slot> {
        if let Position::Host(object) = position {
            if let Some(own) = self.host_own(object, atom, name) {
                return Some(own);
            }
        }
        let prototype = atom == self.objects.prototype;
        if prototype
            && matches!(
                (allocation, position),
                (Allocation::Closure { .. }, Position::Allocation(..))
            )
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
        match position {
            Position::Intrinsic(holder) => self.holder_own(holder, (prototype, name)),
            _ => None,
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
            let (value, ty) = constant_word(Constant::untyped(Value::number(*value)));
            return Some(Slot { value, ty });
        }
        match holder.global() {
            Some(Global::Constructor(Some(object), _)) if prototype => {
                Some(self.holder_object(object))
            }
            Some(Global::Constructor(None, _)) if prototype => Some(Slot::ANY),
            _ => None,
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
    pub(super) fn realm_global(&mut self, atom: u32) -> Option<Slot> {
        let name = self.objects.names.get(atom as usize)?.clone();
        if self.bare.is_some() {
            return self.host_global(&name);
        }
        let Some(&(_, holder, _)) = GLOBAL_HOLDERS.iter().find(|(global, ..)| *global == &*name)
        else {
            return self.host_global(&name);
        };
        Some(self.holder_object(holder))
    }

    /// Whether every value `slot` holds is the realm's own object (a realm holder or a native's
    /// function), which a closed build holds whole.
    pub fn realm_held(&self, slot: Slot) -> bool {
        let sites = self.sites(slot.value);
        !sites.is_empty()
            && sites.iter().all(|&site| {
                matches!(
                    self.sites[site as usize].0,
                    Position::Intrinsic(_) | Position::Native(_)
                )
            })
    }

    /// Only closure prototypes. A join with an immediate keeps the same
    /// sites, so the sites alone cannot rule out absence.
    pub fn prototype_object(&self, slot: Slot) -> bool {
        let sites = self.sites(slot.value);
        !sites.is_empty()
            && slot.ty.is_subtype(Type::language(ValueType::Object))
            && sites.iter().all(|&site| matches!(self.sites[site as usize].0, Position::Prototype(_)))
    }

    /// All field joins, including stores through unknown keys.
    pub fn cells_of(&self, site: Site) -> impl Iterator<Item = (u32, Slot)> + '_ {
        self.objects.cells_of(site)
    }

    /// A prototype needs no storage if every field is held whole. Walk the
    /// graph once per proof. An edge to an unfinished site needs identity
    /// at runtime, while a shared, finished child needs no further work.
    pub fn prototype_held(&self, root: Slot, leaf: fn(&Self, Slot) -> bool) -> bool {
        if !self.prototype_object(root) {
            return false;
        }
        let mut active = crate::bitset::BitSet::default();
        let mut done = crate::bitset::BitSet::default();
        let mut work = smallvec::SmallVec::<[(Site, bool); 8]>::new();
        work.extend(self.sites(root.value).iter().map(|&site| (site, false)));
        while let Some((site, exiting)) = work.pop() {
            let index = site as usize;
            if exiting {
                active.remove(index);
                done.insert_growing(index);
            } else if !done.contains(index) {
                if !active.insert_growing(index) {
                    return false;
                }
                work.push((site, true));
                for field in self.objects.fields(site).filter(|&value| !leaf(self, value)) {
                    if !self.prototype_object(field) {
                        return false;
                    }
                    work.extend(self.sites(field.value).iter().map(|&child| (child, false)));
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
                _ => None,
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
                        _ => None,
                    },
                    _ => None,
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
