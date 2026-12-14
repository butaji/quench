//! The numeric length overload has a fresh backing. Other overloads can
//! share storage, iterate a source, or invoke user conversions.
use super::*;
use crate::heap::TypedArrayKind;
use crate::staged::abstract_frame::Effect;
use crate::staged::abstract_host::numbers::exact_number;
use crate::vm::typed_array::accessors::{geometry_getter, geometry_value};

impl Abstract {
    pub(in crate::staged) fn view_kind(&self, position: Position) -> Option<TypedArrayKind> {
        match position {
            Position::Native(native) => TypedArrayKind::of_constructor(native),
            Position::Intrinsic(Holder::Uint8ArrayConstructor) => Some(TypedArrayKind::Uint8),
            _ => None,
        }
    }

    fn view_constructor(&self, callee: Slot) -> Option<TypedArrayKind> {
        if callee.ty != Type::language(ValueType::Function) {
            return None;
        }
        let &[id] = self.sites(callee.value) else {
            return None;
        };
        self.view_kind(self.sites[id as usize].0)
    }

    #[cold]
    pub(in crate::staged) fn new_view(
        &mut self,
        at: (u32, u32),
        callee: Slot,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let kind = self.view_constructor(callee)?;
        let length = match args {
            [] => Some(0),
            [size] if size.ty.is_subtype(Type::NUMBER) => {
                exact_number(*size).and_then(|n| crate::units::to_index(n.as_number()?))
            }
            _ => return None,
        };
        let position = Position::View(at.0, at.1, kind.native());
        let site = self.site_at(position, Allocation::Empty);
        let value = self.record_of(site, super::super::abstract_word::AbstractWord::TOP);
        let record = Slot {
            value,
            ty: Type::language(ValueType::Object),
        };
        // Limit virtual allocations to byte counts in the signed index
        // domain. Keep larger requests on the throwing allocation path.
        let fixed = length.filter(|n| {
            n.checked_mul(kind.width())
                .is_some_and(|b| i32::try_from(b).is_ok())
        });
        self.join_view(site, fixed);
        let effect = match fixed {
            Some(_) => Effect::FreshView(site),
            None => Effect::Callee(callee),
        };
        Some((effect, record))
    }

    fn join_view(&mut self, site: Site, length: Option<usize>) {
        let old = self.objects.views.entry(site).or_insert(length);
        if old.is_some() && *old != length {
            *old = None;
            self.changed(Location::Object(site));
        }
    }

    pub(in crate::staged) fn expose_view_prototype(&mut self) {
        if !self.objects.exposed_view_prototype {
            self.objects.exposed_view_prototype = true;
            self.changed(Location::ViewPrototype);
        }
    }

    pub(in crate::staged) fn view_geometry(
        &mut self,
        site: Site,
        native: Native,
        name: &str,
    ) -> Option<Value> {
        self.watch(Location::ViewPrototype);
        if self.objects.exposed_view_prototype {
            return None;
        }
        let length = self.objects.views.get(&site).copied().flatten()?;
        let kind = TypedArrayKind::of_constructor(native)?;
        length.checked_mul(kind.width())?;
        let getter = geometry_getter(name)?;
        let value = geometry_value(getter, kind, 0, Some(length));
        if value.is_none() {
            // A buffer reference can detach the backing through another
            // alias. Wake this site's dimension readers before reusing it.
            self.join_view(site, None);
        }
        value
    }
}
