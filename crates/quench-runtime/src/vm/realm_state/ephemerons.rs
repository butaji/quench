//! Ephemeron root registration and post-collection pruning for inactive secondary realms.

use super::*;

pub(in crate::vm) fn for_each_error_intrinsic_edge(
    intrinsics: &ErrorRealmIntrinsics,
    mut visit: impl FnMut(Value),
) {
    for value in [
        intrinsics.constructor,
        intrinsics.stack_getter,
        intrinsics.stack_setter,
    ]
    .into_iter()
    .chain(intrinsics.host_formatter)
    .chain(
        intrinsics
            .call_sites
            .into_iter()
            .flat_map(|sites| [sites.constructor, sites.prototype]),
    ) {
        visit(value);
    }
}

pub(in crate::vm) fn for_each_regexp_intrinsic_edge(
    intrinsics: &regexp::RegExpIntrinsics,
    mut visit: impl FnMut(Value),
) {
    for value in [intrinsics.constructor, intrinsics.prototype]
        .into_iter()
        .chain(intrinsics.result_template.map(|template| template.anchor))
        .chain(intrinsics.builtin_exec.get())
    {
        visit(value);
    }
}

pub(in crate::vm) fn for_each_iterator_prototype_edge(
    prototypes: &IteratorRealmPrototypes,
    mut visit: impl FnMut(Value),
) {
    for value in [
        prototypes.helper,
        prototypes.wrapper,
        prototypes.generator,
        prototypes.async_generator,
    ] {
        visit(value);
    }
}

pub(in crate::vm) fn for_each_intl_edge(
    table: &IntlRealmIntrinsics,
    mut visit: impl FnMut(Value),
) {
    for &value in table.values() {
        if !value.is_undefined() {
            visit(value);
        }
    }
}

impl Realm {
    /// Whether `realm` is neither the currently active realm (`self.globals`) nor `main_realm`.
    #[inline]
    pub(in crate::vm) fn is_secondary_inactive(&self, realm: Value, main_realm: Value) -> bool {
        realm != self.globals && realm != main_realm
    }

    /// Registers every edge belonging to an inactive secondary realm into `OwnedRoots` keyed by
    /// that realm's global object so unreachable realms and all their intrinsics are collected.
    pub(in crate::vm) fn push_secondary_owned_edges(
        &self,
        main_realm: Value,
        own: &mut impl FnMut(Value, Value),
    ) {
        self.push_secondary_lexical_edges(main_realm, own);
        self.push_secondary_intrinsic_table_edges(main_realm, own);
        self.push_secondary_extra_intrinsic_edges(main_realm, own);
    }

    fn push_secondary_lexical_edges(
        &self,
        main_realm: Value,
        own: &mut impl FnMut(Value, Value),
    ) {
        if let Some(parked) = &self.parked
            && self.is_secondary_inactive(parked.global(), main_realm)
        {
            let global = parked.global();
            for &value in parked.state.bindings.values() {
                own(global, value);
            }
            parked.prototypes.for_each_value(|value| own(global, value));
            own(global, parked.promise_constructor);
        }
        for (&global, state) in &self.global_lexical_states {
            if self.is_secondary_inactive(global, main_realm) {
                for &value in state.bindings.values() {
                    own(global, value);
                }
            }
        }
    }

    fn push_secondary_intrinsic_table_edges(
        &self,
        main_realm: Value,
        own: &mut impl FnMut(Value, Value),
    ) {
        for (&(realm, _), &prototype) in &self.intrinsics.builtin_prototypes {
            if self.is_secondary_inactive(realm, main_realm) {
                own(realm, prototype);
            }
        }
        for (&(realm, _), &constructor) in &self.intrinsics.function_constructors {
            if self.is_secondary_inactive(realm, main_realm) {
                own(realm, constructor);
            }
        }
        for (&realm, &constructor) in self.intrinsics.promise_constructors.iter() {
            if self.is_secondary_inactive(realm, main_realm) {
                own(realm, constructor);
            }
        }
        for (&(realm, _), template) in &self.intrinsics.arguments_objects {
            if self.is_secondary_inactive(realm, main_realm) {
                own(realm, template.anchor);
            }
        }
    }

    fn push_secondary_extra_intrinsic_edges(
        &self,
        main_realm: Value,
        own: &mut impl FnMut(Value, Value),
    ) {
        for (&realm, intrinsics) in self.intrinsics.error_intrinsics.iter() {
            if self.is_secondary_inactive(realm, main_realm) {
                for_each_error_intrinsic_edge(intrinsics, |value| own(realm, value));
            }
        }
        for (&realm, intrinsics) in self.intrinsics.regexp_intrinsics.iter() {
            if self.is_secondary_inactive(realm, main_realm) {
                for_each_regexp_intrinsic_edge(intrinsics, |value| own(realm, value));
            }
        }
        for (&realm, table) in self.intrinsics.intl.iter() {
            if self.is_secondary_inactive(realm, main_realm) {
                for_each_intl_edge(table, |value| own(realm, value));
            }
        }
        for (&realm, prototypes) in self.intrinsics.iterator_prototypes.iter() {
            if self.is_secondary_inactive(realm, main_realm) {
                for_each_iterator_prototype_edge(prototypes, |value| own(realm, value));
            }
        }
    }

    /// Drops dead inactive secondary realms from parked/lexical state and all intrinsic tables.
    pub(in crate::vm) fn prune_dead_secondary_realms(
        &mut self,
        main_realm: Value,
        mut is_live: impl FnMut(Value) -> bool,
    ) {
        if !self.has_potential_secondary_realms(main_realm) {
            return;
        }
        let active = self.globals;
        let mut keep = |realm: Value| realm == active || realm == main_realm || is_live(realm);
        if self.parked.as_ref().is_some_and(|p| !keep(p.global())) {
            self.parked = None;
        }
        self.global_lexical_states.retain(|&global, _| keep(global));
        self.prune_dead_intrinsics(&mut keep);
    }

    fn has_potential_secondary_realms(&self, main_realm: Value) -> bool {
        self.parked.is_some()
            || !self.global_lexical_states.is_empty()
            || self.globals != main_realm
            || self.intrinsics.promise_constructors.len() > 1
            || self.intrinsics.error_intrinsics.len() > 1
            || self.intrinsics.regexp_intrinsics.len() > 1
            || self.intrinsics.iterator_prototypes.len() > 1
            || self.intrinsics.intl.len() > 1
            || self
                .intrinsics
                .builtin_prototypes
                .keys()
                .any(|(realm, _)| self.is_secondary_inactive(*realm, main_realm))
            || self
                .intrinsics
                .arguments_objects
                .keys()
                .any(|(realm, _)| self.is_secondary_inactive(*realm, main_realm))
            || self
                .intrinsics
                .function_constructors
                .keys()
                .any(|(realm, _)| self.is_secondary_inactive(*realm, main_realm))
    }

    fn prune_dead_intrinsics(&mut self, keep: &mut impl FnMut(Value) -> bool) {
        self.intrinsics
            .builtin_prototypes
            .retain(|&(realm, _), _| keep(realm));
        self.intrinsics
            .function_constructors
            .retain(|&(realm, _), _| keep(realm));
        self.intrinsics
            .arguments_objects
            .retain(|&(realm, _), _| keep(realm));
        self.intrinsics
            .promise_constructors
            .retain(|&realm, _| keep(realm));
        self.intrinsics
            .error_intrinsics
            .retain(|&realm, _| keep(realm));
        self.intrinsics
            .regexp_intrinsics
            .retain(|&realm, _| keep(realm));
        self.intrinsics
            .iterator_prototypes
            .retain(|&realm, _| keep(realm));
        self.intrinsics.intl.retain(|&realm, _| keep(realm));
    }
}
