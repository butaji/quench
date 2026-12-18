//! embedding API: lazy properties.

use super::*;
use super::super::lazy_data_property::{LazyMember, LazyMembers};
use crate::vm::static_atoms::PropertyName;

impl Vm {
    pub(crate) fn pending_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        key: RootId,
        listener: RootId,
        index: u32,
    ) -> Result<Option<Value>, JsError> {
        let holder = self.embedding_value(holder)?;
        let key = self.embedding_value(key)?;
        let listener = self.embedding_value(listener)?;
        // Lazy data properties have string keys.
        let Some(atom) = self.string_key_atom(key) else {
            return Ok(None);
        };
        let key = PropertyKey::string(atom);
        Ok(self.pending_lazy_data_property(holder, key, listener, index))
    }

    pub(crate) fn materialize_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        name: PropertyName<'_>,
    ) -> Result<(), JsError> {
        let holder = self.embedding_value(holder)?;
        let program = self.embedding_program()?;
        let key = PropertyKey::string(self.property_name_atom(name));
        self.materialize_lazy_data_property(&program, holder, key)
    }

    /// `startup_data_property_rooted`, after materializing `holder`'s member `name` when it is
    /// still a lazy data property, so a host reads a lazily installed intrinsic as built.
    pub(crate) fn materialized_startup_data_property_rooted(
        &mut self,
        holder: RootId,
        name: PropertyName<'_>,
    ) -> Result<Option<Value>, JsError> {
        let Some(holder) = self.root_value(holder) else {
            return Ok(None);
        };
        let Some(atom) = self.lookup_property_name(name) else {
            return Ok(None);
        };
        let program = self.embedding_program()?;
        self.materialize_lazy_data_property(&program, holder, PropertyKey::string(atom))?;
        Ok(self.startup_data_property(holder, name))
    }

    pub(crate) fn is_pending_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        name: PropertyName<'_>,
    ) -> Result<bool, JsError> {
        let holder = self.embedding_value(holder)?;
        let key = PropertyKey::string(self.property_name_atom(name));
        Ok(self.is_pending_lazy_data_property(holder, key))
    }

    pub(crate) fn define_lazy_group_rooted<'a>(
        &mut self,
        holder: RootId,
        members: impl Iterator<Item = (PropertyName<'a>, bool)>,
        completes_keys: bool,
        initializer: RootId,
    ) -> Result<(), JsError> {
        let holder = self.embedding_value(holder)?;
        let initializer = self.embedding_value(initializer)?;
        let program = self.embedding_program()?;
        let members: Vec<(Atom, bool)> = members
            .map(|(name, enumerable)| (self.property_name_atom(name), enumerable))
            .collect();
        self.define_lazy_names(&program, holder, members.into_iter(), completes_keys, initializer)
    }

    /// Defines `members` (a name and whether it is enumerable while pending) on `holder` as one
    /// lazy group that `initializer` defines, as the layer's lazy namespace groups are. This is the
    /// one definer a layer calls, with the holder and initializer as values.
    pub fn define_lazy_members(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        members: &[(Atom, bool)],
        initializer: Value,
    ) -> Result<(), JsError> {
        self.define_lazy_names(p, holder, members.iter().copied(), false, initializer)
    }

    /// Defines `members` (a rooted string or symbol key, whether it is enumerable while
    /// pending, and whether `initializer` defines it itself) on `holder` as one lazy group
    /// (`LazyMember`).
    pub(crate) fn define_lazy_members_rooted(
        &mut self,
        holder: RootId,
        members: &[(RootId, bool, bool)],
        initializer: RootId,
    ) -> Result<(), JsError> {
        let holder = self.embedding_value(holder)?;
        let initializer = self.embedding_value(initializer)?;
        let program = self.embedding_program()?;
        // Validate every key before allocating environments or exposing
        // the first descriptor to a proxy. Roots keep guest keys alive.
        let mut checked = LazyMembers::with_capacity(members.len());
        for &(key, enumerable, redefined) in members {
            let key = self.embedding_value(key)?;
            checked.push(LazyMember::guest(
                self, key, enumerable, redefined,
            )?);
        }
        self.define_lazy_data_properties::<false>(&program, holder, &checked, false, initializer)
    }
}
