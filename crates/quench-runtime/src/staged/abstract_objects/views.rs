//! Views share the original allocation's backing across arbitrary windows.
mod elements;
use super::*;
use crate::heap::TypedArrayKind;
use crate::staged::abstract_frame::Effect;
use crate::staged::abstract_host::numbers::exact_number;
use crate::vm::typed_array::accessors::{geometry_getter, geometry_value};
use crate::vm::typed_array_construct::buffer_views::{aligned_offset, view_length};
use elements::Initial;
pub use elements::ViewAccess;
pub(in crate::staged) use elements::Contents;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::staged) struct View {
    pub(in crate::staged) backing: Site,
    offset: usize,
    initial: Initial,
    pub(in crate::staged) length: Option<usize>,
}

fn index(slot: Slot) -> Option<usize> {
    crate::units::to_index(exact_number(slot)?.as_number()?)
}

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
        context: crate::staged::DecodeContext<'_>,
        at: (u32, u32),
        callee: Slot,
        args: &[Slot],
    ) -> Option<(Effect, Slot)> {
        let kind = self.view_constructor(callee)?;
        let (source, offset, length) = match args {
            [] => (None, 0, Some(0)),
            [size] if size.ty.is_subtype(Type::NUMBER) => (None, 0, index(*size)),
            [source, rest @ ..] => self.object_view(context, kind, *source, rest)?,
        };
        // Virtual allocations stay within the signed index domain.
        let length = length.filter(|&n| {
            kind.byte_length(n)
                .is_some_and(|b| i32::try_from(b).is_ok())
        });
        let position = Position::View(at.0, at.1, kind.native(), source);
        let site = self.site_at(position, Allocation::Empty);
        let backing =
            source.unwrap_or_else(|| self.site_at(Position::Backing(site), Allocation::Empty));
        self.join_view(
            site,
            View {
                initial: self.initial_elements(args),
                backing,
                offset,
                length,
            },
        );
        let effect = match length {
            Some(_) => Effect::FreshView(site),
            None => Effect::Callee(callee),
        };
        Some((effect, self.view_record(site)))
    }

    fn object_view(
        &mut self,
        context: crate::staged::DecodeContext<'_>,
        kind: TypedArrayKind,
        source: Slot,
        rest: &[Slot],
    ) -> Option<(Option<Site>, usize, Option<usize>)> {
        if source.ty != Type::language(ValueType::Object) {
            return None;
        }
        let &[site] = self.sites(source.value) else {
            return None;
        };
        if let Position::View(_, _, native, _) = self.sites[site as usize].0 {
            // A typed source copies its internal elements into a new backing.
            // Its public length, iterator and any extra arguments are ignored.
            self.watch(Location::Structure(site));
            let view = *self.objects.views.get(&site)?;
            self.backing_bytes(view.backing)?;
            if !kind.same_content_type(TypedArrayKind::of_constructor(native)?) {
                return None;
            }
            return Some((None, 0, Some(view.length?)));
        }
        if !matches!(self.sites[site as usize].0, Position::Backing(_)) {
            return Some((None, 0, Some(self.numeric_list(context, site, kind)?)));
        }
        let width = kind.width();
        let bytes = self.backing_bytes(site)?;
        let (offset, requested) = match rest {
            [] => (0, None),
            [offset] => (index(*offset)?, None),
            [offset, length] => (index(*offset)?, Some(index(*length)?)),
            _ => return None,
        };
        let offset = aligned_offset(width, offset).ok()?;
        let length = view_length(width, offset, bytes, requested, false).ok()?;
        Some((Some(site), offset, Some(length)))
    }

    /// The literal producer proved full initialization. Only an unchanged
    /// list of Numbers can skip snapshotting before element conversion.
    fn numeric_list(
        &mut self,
        context: crate::staged::DecodeContext<'_>,
        site: Site,
        kind: TypedArrayKind,
    ) -> Option<usize> {
        self.watch(Location::Object(site));
        if kind.is_bigint()
            || self.objects.modified.contains(site as usize)
            || self.objects.released.contains(site as usize)
            || self.objects.links.contains_key(&site)
        {
            return None;
        }
        let length = self.numeric_literal_length(context, site)?;
        let prototype = self.holder_site(Holder::ArrayPrototype);
        self.watch(Location::ArrayIteration);
        if self.objects.unknown_array_iteration || !self.pristine(prototype) {
            return None;
        }
        self.objects.view_inputs.insert_growing(site as usize);
        Some(length)
    }

    /// Inspect a constant run only on first demand. Register definitions
    /// already joined their element types and proved presence separately.
    #[cold]
    fn numeric_literal_length(
        &mut self,
        context: crate::staged::DecodeContext<'_>,
        site: Site,
    ) -> Option<usize> {
        match self.allocation(site) {
            Allocation::ConstArray { constant, count } => {
                let length = usize::from(count);
                let numeric = self.objects.view_inputs.contains(site as usize)
                    || (0..length).all(|i| {
                        context
                            .constant(constant as usize + i)
                            .and_then(|c| c.value.as_number())
                            .is_some()
                    });
                numeric.then_some(length)
            }
            Allocation::Array {
                one_based: false, ..
            } => {
                let length = self.dense_at(site)?;
                let ty = self.own(site, ELEMENTS).ty;
                (length == 0 || (ty != Type::NEVER && ty.is_subtype(Type::NUMBER)))
                    .then_some(length as usize)
            }
            _ => None,
        }
    }

    fn backing_bytes(&mut self, backing: Site) -> Option<usize> {
        let Position::Backing(root) = self.sites[backing as usize].0 else {
            return None;
        };
        let Position::View(_, _, native, None) = self.sites[root as usize].0 else {
            return None;
        };
        self.watch(Location::Structure(backing));
        self.watch(Location::Structure(root));
        if self.objects.released.contains(backing as usize) {
            return None;
        }
        let kind = TypedArrayKind::of_constructor(native)?;
        kind.byte_length(self.objects.views.get(&root)?.length?)
    }

    fn view_record(&mut self, site: Site) -> Slot {
        Slot {
            value: self.record_of(site, super::super::abstract_word::AbstractWord::TOP),
            ty: Type::language(ValueType::Object),
        }
    }

    fn join_view(&mut self, site: Site, view: View) {
        let old = self.objects.views.entry(site).or_insert(view);
        if old.initial != view.initial {
            old.initial = Initial::Unknown;
        }
        if old.length.is_some() && (old.length != view.length || old.offset != view.offset) {
            old.length = None;
            self.changed(Location::Object(site));
        }
    }

    pub(in crate::staged) fn backing(&self, site: Site) -> Option<Site> {
        match self.sites[site as usize].0 {
            Position::Backing(_) => Some(site),
            _ if self.objects.virtual_views.contains(site as usize) => Some(site),
            _ if self.objects.view_inputs.contains(site as usize) => Some(site),
            _ => Some(self.objects.views.get(&site)?.backing),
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
    ) -> Option<Slot> {
        self.watch(Location::ViewPrototype);
        if self.objects.exposed_view_prototype {
            return None;
        }
        let view = *self.objects.views.get(&site)?;
        self.backing_bytes(view.backing)?;
        geometry_value(
            geometry_getter(name)?,
            TypedArrayKind::of_constructor(native)?,
            view.offset,
            Some(view.length?),
            || self.view_record(view.backing),
            super::super::abstract_realm::constant_slot,
        )
    }
}
