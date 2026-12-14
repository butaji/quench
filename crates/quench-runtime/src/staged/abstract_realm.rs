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

    /// The prototype allocated with one local closure. The identity stays
    /// with its owner, so a dynamic choice of objects cannot use this proof.
    fn prototype_owner(&self, slot: Slot) -> Option<Site> {
        let &[site] = self.sites(slot.value) else { return None };
        let Position::Prototype(owner) = self.sites[site as usize].0 else { return None };
        (slot.ty == Type::language(ValueType::Object)).then_some(owner)
    }

    /// Install a method on its local prototype only when the ordinary
    /// descriptor and the closure are known. Accessors and dynamic keys
    /// can run guest code and must keep their full protocol.
    pub(super) fn define_method(
        &mut self,
        body: u32,
        target: Slot,
        key: Slot,
        descriptor: crate::api::DescriptorFields<Slot>,
    ) -> Option<()> {
        let owner = self.prototype_owner(target)?;
        let Position::Allocation(source, _) = self.sites[owner as usize].0 else { return None };
        if body != source || descriptor.writable != Some(true) {
            return None;
        }
        let method = descriptor.value?;
        super::abstract_program::closure(self, method)?;
        let atom = self.property_atom(key)?;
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
        self.prototype_owner(slot).is_some()
    }

    /// The fields the records of `site` hold, each with the join of every value stored there, the
    /// stores of keys the solve does not know (`ANY_KEY`) included.
    pub fn cells_of(&self, site: Site) -> impl Iterator<Item = (u32, Slot)> + '_ {
        self.objects.cells.range((site, 0)..=(site, u32::MAX)).map(|(&(_, atom), &value)| (atom, value))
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
