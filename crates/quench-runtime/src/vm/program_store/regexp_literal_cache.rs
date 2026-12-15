//! ProgramStore: regexp literal cache.

use quench_rows::ShapeId;

use super::*;
use crate::vm::cache_dependents::HeldCache;

/// The one object a callee-argument RegExp literal site shares (`Vm::regexp_literal_argument_of`),
/// and what keeps it unobservable: it is answered again only in `frame`, the frame of the
/// evaluation that made it (`lane_allocations::regexp_argument_key`), while the current realm is
/// `realm`. The share is held (`HeldCache`) on the values of `RegExp.prototype`'s shape and on the
/// `@@species` fuse of `constructor`, so a write to either empties it.
pub(crate) struct RegExpArgumentShare {
    pub(crate) object: Value,
    /// The layout `object` was proved under: its shape and prototype.
    pub(crate) receiver: (ShapeId, Value),
    pub(crate) frame: usize,
    pub(crate) realm: Value,
    pub(crate) constructor: Value,
    /// The exact shape of `RegExp.prototype`, whose values the share holds.
    pub(crate) holder_shape: ShapeId,
}

impl ProgramStore {
    pub fn constant(&self, id: ProgramId, index: usize) -> Option<Value> {
        self.constants(id).get(index).copied()
    }

    pub fn constants(&self, id: ProgramId) -> &[Value] {
        self.entry(id).map_or(&[], |entry| &entry.constants[..])
    }

    /// The constants from `start` through `count` of them: the values a constant array copies
    /// into its run (`Vm::const_array_elements`).
    pub fn constant_range(&self, id: ProgramId, start: usize, count: usize) -> Option<&[Value]> {
        let end = start.checked_add(count)?;
        self.constants(id).get(start..end)
    }

    /// The holder array of the constant array of `count` constants from `start`, if one was made:
    /// the array whose run the program's literals of that range retain.
    pub(crate) fn cached_const_array(
        &self,
        id: ProgramId,
        start: usize,
        count: usize,
    ) -> Option<Value> {
        let key = const_array_key(start, count)?;
        self.entry(id)?.const_arrays.get(&key).copied()
    }

    /// Keeps `holder`, the array owning the run of the constant array of `count` constants from
    /// `start`, as the program's root for it: its values are traced while the program is.
    pub(crate) fn cache_const_array(
        &mut self,
        id: ProgramId,
        start: usize,
        count: usize,
        holder: Value,
    ) {
        let Some(key) = const_array_key(start, count) else {
            return;
        };
        if let Some(entry) = self.entry_mut(id) {
            entry.const_arrays.insert(key, holder);
        }
    }

    pub(crate) fn function_source(&self, id: ProgramId, function: u32) -> Option<Value> {
        self.entry(id)?
            .function_sources
            .get(function as usize)
            .copied()
            .flatten()
    }

    pub(crate) fn cache_function_source(
        &mut self,
        id: ProgramId,
        function: u32,
        source: Value,
    ) -> Option<Value> {
        let entry = self.entry_mut(id)?;
        (function < entry.residual.functions.capacity() as u32).then_some(())?;
        Some(*grown_slot(&mut entry.function_sources, function as usize).get_or_insert(source))
    }

    pub(crate) fn regexp_literal_meta(
        &self,
        id: ProgramId,
        site: usize,
    ) -> Option<Rc<crate::heap::RegExpMeta>> {
        self.entry(id)?.regexp_literals.get(site)?.clone()
    }

    /// The object receiver-only literal `site` of program `id` shares, while its fuses hold.
    pub(crate) fn regexp_literal_receiver(&self, id: ProgramId, site: usize) -> Option<Value> {
        self.entry(id)?
            .regexp_receivers
            .get(site)?
            .as_ref()?
            .with(|object| *object)
    }

    /// Keeps `object`, held by `cache`, as the one object receiver-only literal `site` evaluates to.
    pub(crate) fn cache_regexp_literal_receiver(
        &mut self,
        id: ProgramId,
        site: usize,
        cache: HeldCache<Value>,
    ) {
        if let Some(entry) = self.entry_mut(id) {
            *grown_slot(&mut entry.regexp_receivers, site) = Some(cache);
        }
    }

    /// The share of callee-argument literal `site` of program `id` (`Vm::regexp_literal_argument_of`), held
    /// while its facts hold.
    pub(crate) fn regexp_literal_argument(
        &self,
        id: ProgramId,
        site: usize,
    ) -> Option<&HeldCache<RegExpArgumentShare>> {
        self.entry(id)?.regexp_arguments.get(site)?.as_ref()
    }

    /// Keeps `share`, held by `cache`, as callee-argument literal `site`'s shared object, in place of any
    /// object it shared before, which it never answers again.
    pub(crate) fn cache_regexp_literal_argument(
        &mut self,
        id: ProgramId,
        site: usize,
        cache: HeldCache<RegExpArgumentShare>,
    ) {
        if let Some(entry) = self.entry_mut(id) {
            *grown_slot(&mut entry.regexp_arguments, site) = Some(cache);
        }
    }

    /// Drops callee-argument literal `site`'s shared object, which it never answers again.
    pub(crate) fn forget_regexp_literal_argument(&mut self, id: ProgramId, site: usize) {
        if let Some(slot) = self
            .entry_mut(id)
            .and_then(|entry| entry.regexp_arguments.get_mut(site))
        {
            *slot = None;
        }
    }

    pub(crate) fn cache_regexp_literal_meta(
        &mut self,
        id: ProgramId,
        site: usize,
        meta: Rc<crate::heap::RegExpMeta>,
    ) -> bool {
        let Some(entry) = self.entry_mut(id) else {
            return false;
        };
        if site >= entry.regexp_literals.len()
            && site < entry.residual.regexp_literal_sites.capacity()
        {
            entry.regexp_literals.resize(site + 1, None);
        }
        let Some(cached) = entry.regexp_literals.get_mut(site) else {
            return false;
        };
        if cached.is_none() {
            *cached = Some(meta);
        }
        true
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn regexp_literal_record_count(&self, id: ProgramId) -> usize {
        self.entry(id).map_or(0, |entry| {
            entry
                .regexp_literals
                .iter()
                .filter(|site| site.is_some())
                .count()
        })
    }

    /// Appends the values the stored programs keep alive to `roots`: every program's for a
    /// full collection, for a minor one only those of programs whose roots changed since
    /// they were last traced, until as many minor collections as promote a value under `age`
    /// (or under the age of an earlier collection, if that was fewer) have traced them.
    pub(crate) fn extend_roots(&mut self, roots: &mut Vec<Value>, full: bool, age: PromotionAge) {
        for entry in self.programs.iter_mut().flatten() {
            if full {
                entry.minor_root_traces = 0;
            } else if entry.minor_root_traces == 0 {
                continue;
            } else {
                entry.minor_root_traces = entry.minor_root_traces.min(age.minors()) - 1;
            }
            roots.extend_from_slice(&entry.constants);
            roots.extend(entry.const_arrays.values().copied());
            roots.extend(entry.function_sources.iter().flatten().copied());
            roots.extend(
                entry
                    .regexp_receivers
                    .iter()
                    .flatten()
                    .filter_map(|cache| cache.with(|object| *object)),
            );
            roots.extend(
                entry
                    .regexp_arguments
                    .iter()
                    .flatten()
                    .flat_map(|cache| {
                        cache
                            .with(|share| [share.object, share.realm, share.constructor])
                            .into_iter()
                            .flatten()
                    }),
            );
            roots.extend(entry.module_environment);
            roots.extend(entry.root_constants.environment.get());
            roots.extend(entry.import_meta);
            roots.extend(entry.module_imports.iter().map(|(_, import)| match import {
                ModuleImport::Value(value) => *value,
                ModuleImport::Binding(_, _, fallback) => *fallback,
            }));
        }
    }
}

/// The key of a constant array: its first constant and its count, each a `u32` in the program's
/// constant table; `None` for a range no table holds.
fn const_array_key(start: usize, count: usize) -> Option<(u32, u32)> {
    Some((u32::try_from(start).ok()?, u32::try_from(count).ok()?))
}
