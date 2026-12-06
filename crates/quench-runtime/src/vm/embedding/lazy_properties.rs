//! embedding API: lazy properties.

use super::*;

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
        let Some(name) = self.core.heap.string(key).cloned() else {
            return Ok(None);
        };
        let key = PropertyKey::string(self.intern_js_atom(&name));
        Ok(self.pending_lazy_data_property(holder, key, listener, index))
    }

    pub(crate) fn materialize_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        name: &str,
    ) -> Result<(), JsError> {
        let holder = self.embedding_value(holder)?;
        let program = self.embedding_program()?;
        let key = PropertyKey::string(self.intern_atom(name));
        self.materialize_lazy_data_property(&program, holder, key)
    }

    /// `startup_data_property_rooted`, after materializing `holder`'s member `name` when it is
    /// still a lazy data property, so a host reads a lazily installed intrinsic as built.
    pub(crate) fn materialized_startup_data_property_rooted(
        &mut self,
        holder: RootId,
        name: &str,
    ) -> Result<Option<Value>, JsError> {
        let Some(holder) = self.root_value(holder) else {
            return Ok(None);
        };
        let Some(atom) = self.lookup_atom(name) else {
            return Ok(None);
        };
        let program = self.embedding_program()?;
        self.materialize_lazy_data_property(&program, holder, PropertyKey::string(atom))?;
        Ok(self.startup_data_property(holder, name))
    }

    pub(crate) fn is_pending_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        name: &str,
    ) -> Result<bool, JsError> {
        let holder = self.embedding_value(holder)?;
        let key = PropertyKey::string(self.intern_atom(name));
        Ok(self.is_pending_lazy_data_property(holder, key))
    }

    pub(crate) fn define_lazy_data_properties_rooted(
        &mut self,
        holder: RootId,
        names: &[&str],
        enumerable: bool,
        initializer: RootId,
    ) -> Result<(), JsError> {
        let members = names
            .iter()
            .map(|name| (*name, enumerable))
            .collect::<Vec<_>>();
        self.define_lazy_group_rooted(holder, &members, false, initializer)
    }

    pub(crate) fn define_lazy_group_rooted(
        &mut self,
        holder: RootId,
        members: &[(&str, bool)],
        completes_keys: bool,
        initializer: RootId,
    ) -> Result<(), JsError> {
        let holder = self.embedding_value(holder)?;
        let initializer = self.embedding_value(initializer)?;
        let program = self.embedding_program()?;
        let keys = self.root_member_keys(members);
        let values = keys
            .iter()
            .zip(members)
            .map(
                |(&key, &(_, enumerable))| super::super::lazy_data_property::LazyMember {
                    key: self.core.heap.root_value(key).unwrap(),
                    enumerable,
                    redefined: false,
                },
            )
            .collect::<Vec<_>>();
        let defined = self.define_lazy_data_properties(
            &program,
            holder,
            &values,
            completes_keys,
            initializer,
        );
        for key in keys {
            self.core.heap.release_root(key);
        }
        defined
    }

    /// Roots the string keys of `members`, each sharing the atom table's text.
    fn root_member_keys(&mut self, members: &[(&str, bool)]) -> Vec<RootId> {
        members
            .iter()
            .map(|(name, _)| {
                // The key shares the atom table's text.
                let atom = self.intern_atom(name);
                let name = self.core.heap.alloc_string(self.atom_value(atom));
                self.core.heap.root(name)
            })
            .collect::<Vec<_>>()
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
        let members = members
            .iter()
            .map(|&(key, enumerable, redefined)| {
                Ok(super::super::lazy_data_property::LazyMember {
                    key: self.embedding_value(key)?,
                    enumerable,
                    redefined,
                })
            })
            .collect::<Result<Vec<_>, JsError>>()?;
        // An initializer that redefines members decides the holder's final keys, so listing
        // them with symbols or fixing the holder's integrity materializes the group first.
        let completes_keys = members.iter().any(|member| member.redefined);
        self.define_lazy_data_properties(&program, holder, &members, completes_keys, initializer)
    }
}
