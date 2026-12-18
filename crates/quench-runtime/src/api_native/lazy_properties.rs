//! Native context API: lazy properties.

use super::*;
use crate::PropertyName;
use crate::bytecode::Atom;

impl<'a> NativeContext<'a> {
    /// Runs the initializer of `name`'s lazy group on `holder` if it is still lazy; otherwise
    /// does nothing, and runs no guest code.
    /// The pending value a binding of `holder`'s member `key` holds while the member is still a
    /// lazy data property, or `None` when it is not. `listener` is then called with `index` and
    /// the member's value when its group materializes; until then script's writes and deletes of
    /// the member materialize the group first, and reading the pending value through a binding
    /// reads the member.
    pub fn pending_lazy_data_property_rooted(
        &mut self,
        holder: RootId,
        key: RootId,
        listener: RootId,
        index: u32,
    ) -> Result<Option<RootId>, RootedError> {
        let pending = self
            .vm
            .pending_lazy_data_property_rooted(holder, key, listener, index)
            .map_err(|error| self.error(error))?;
        Ok(pending.map(|value| self.scoped_value(value)))
    }

    pub fn materialize_lazy_data_property_rooted<'n>(
        &mut self,
        holder: RootId,
        name: impl Into<PropertyName<'n>>,
    ) -> Result<(), RootedError> {
        self.vm
            .materialize_lazy_data_property_rooted(holder, name.into())
            .map_err(|error| self.error(error))
    }

    /// Whether `holder`'s own property `name` is still a lazy data property, observing nothing:
    /// its group has not materialized and script has not replaced it, so it holds the value
    /// its initializer will define.
    pub fn is_pending_lazy_data_property_rooted<'n>(
        &mut self,
        holder: RootId,
        name: impl Into<PropertyName<'n>>,
    ) -> Result<bool, RootedError> {
        self.vm
            .is_pending_lazy_data_property_rooted(holder, name.into())
            .map_err(|error| self.error(error))
    }

    /// Defines each of `names` on `holder` as a lazy data property of its own group, all sharing
    /// `initializer`: the first observation of one runs `initializer(holder, name)`, which builds
    /// that member alone. For a holder of many independent members (a module's functions), so a
    /// program pays only for the members it touches.
    pub fn define_lazy_members_each_rooted<'n, N: Into<PropertyName<'n>> + Copy>(
        &mut self,
        holder: RootId,
        names: &[N],
        enumerable: bool,
        initializer: RootId,
    ) -> Result<(), RootedError> {
        let atoms: Vec<Atom> = names.iter().map(|&name| self.vm.property_name_atom(name.into())).collect();
        self.vm
            .define_lazy_slots(&[holder], atoms.into_iter(), enumerable, initializer)
            .map_err(|error| self.error(error))
    }

    /// Defines `names` on `holder` as one group of writable, configurable lazy data
    /// properties: the first time script observes any of them, `initializer` runs once, with
    /// the startup intrinsics in place, and defines them all.
    pub fn define_lazy_data_properties_rooted<'n, N: Into<PropertyName<'n>> + Copy>(
        &mut self,
        holder: RootId,
        names: &[N],
        enumerable: bool,
        initializer: RootId,
    ) -> Result<(), RootedError> {
        let members = names.iter().map(|&name| (name.into(), enumerable));
        self.vm
            .define_lazy_group_rooted(holder, members, false, initializer)
            .map_err(|error| self.error(error))
    }

    /// Defines `members` (a name and whether it is enumerable) on `holder` as one group of
    /// lazy data properties, like `define_lazy_data_properties_rooted`, whose `initializer`
    /// also adds keys the members do not name: listing `holder`'s keys with its symbols, or
    /// fixing its integrity, materializes the group first.
    pub fn define_lazy_holder_keys_rooted<'n, N: Into<PropertyName<'n>> + Copy>(
        &mut self,
        holder: RootId,
        members: &[(N, bool)],
        initializer: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .define_lazy_group_rooted(holder, members.iter().map(|&(name, enumerable)| (name.into(), enumerable)), true, initializer)
            .map_err(|error| self.error(error))
    }

    /// Defines `members` (a string or symbol key, whether it is enumerable while pending, and
    /// whether `initializer` defines it itself) on `holder` as one group of lazy properties.
    /// A member the initializer defines is removed before it runs, so it gets the attributes
    /// and position the initializer gives it; the others become writable data properties in
    /// place, as `define_lazy_data_properties_rooted` leaves them. While any member is
    /// redefined, script's writes and deletes of the members materialize the group first.
    pub fn define_lazy_members_rooted(
        &mut self,
        holder: RootId,
        members: &[(RootId, bool, bool)],
        initializer: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .define_lazy_members_rooted(holder, members, initializer)
            .map_err(|error| self.error(error))
    }
}

impl<const N: usize> HostClosure<N> {
    /// Bind the common environment once. Each (holder, name) retains its own
    /// lazy state and supplies both arguments to the callback on demand.
    pub fn define_lazy_members_on<'a>(
        self,
        cx: &mut NativeContext<'_>,
        captures: [RootId; N],
        holders: &[RootId],
        names: impl Iterator<Item = crate::PropertyName<'a>>,
        enumerable: bool,
    ) -> Result<(), RootedError> {
        cx.scoped(|cx| {
            let initializer = self.bind(cx, captures)?;
            let atoms: Vec<Atom> = names.map(|name| cx.vm.property_name_atom(name)).collect();
            cx.vm
                .define_lazy_slots(holders, atoms.into_iter(), enumerable, initializer)
                .map_err(|error| cx.error(error))
        })
    }
}

impl HostClosure<2> {
    /// Each capture-free global has an independent lazy slot. Its initializer
    /// retains the defining holder and an index into the host's static bodies.
    /// Replacing a slot before first use therefore needs no bytecode at all.
    pub fn define_global_bodies(
        self,
        cx: &mut NativeContext<'_>,
        holder: RootId,
    ) -> Result<(), RootedError> {
        for (index, body) in cx.vm.host.global_bodies().iter().enumerate() {
            let id = cx.exact_int64(index as i64);
            let initializer = self.bind(cx, [holder, id])?;
            cx.define_lazy_data_properties_rooted(holder, &[crate::PropertyName::from(body.name)], true, initializer)?;
            cx.release_root(initializer);
        }
        Ok(())
    }

    /// Instantiate the same draft the compiler specializes, as a standalone entry.
    /// The lazy group has already restored the writable slot at its original position.
    pub fn initialize_global_body(
        self,
        cx: &mut NativeContext<'_>,
        rule: crate::bytecode::KeyRule,
    ) -> Result<RootId, RootedError> {
        let [holder, id] = self.captures(cx)?;
        let body = cx.from_exact_int64(id)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| cx.vm.host.global_bodies().get(index))
            .ok_or_else(|| RootedError::host("invalid global body index"))?;
        let mut builder = crate::bytecode::ProgramBuilder::new(rule, format!("=({})", body.name));
        let mut draft = (body.draft)(&mut builder);
        draft.parent = None;
        builder.add_function(draft);
        let program = builder.build_validated().map_err(RootedError::host)?;
        let closure = cx.instantiate_program(program)?;
        let key = cx.string_rooted(body.name);
        cx.raw_set(holder, key, closure)?;
        Ok(cx.undefined())
    }
}
