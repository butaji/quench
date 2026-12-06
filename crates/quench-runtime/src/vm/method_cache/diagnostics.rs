//! Profile-aggregate snapshots of the method caches: the entries a report counts and the invalidations they explain. Compiled only with the profile-aggregate feature.

use super::*;

/// Every method cache entry with its site: the inline ways of each recorded site, then the
/// megamorphic sets. Lazy, so a snapshot walks the caches without building a list of them.
#[cfg(feature = "profile-aggregate")]
fn all_method_cache_entries<'a>(
    caches: &'a MethodCacheTable,
    megamorphic: &'a [MethodCacheSet],
) -> impl Iterator<Item = (usize, MethodCache)> + 'a {
    let inline = caches
        .sites()
        .flat_map(|(site, ways)| ways.iter().map(move |entry| (site, *entry)));
    let sets = megamorphic.iter().flat_map(|set| {
        set.entries[..usize::from(set.len)]
            .iter()
            .map(move |entry| (set.site, *entry))
    });
    inline.chain(sets)
}

/// Records every entry that holds a call target as invalidated by `reason`, and counts them.
#[cfg(feature = "profile-aggregate")]
fn snapshot_method_cache_entries(
    invalidated: &mut FxHashMap<MethodCacheKey, InvalidatedMethod>,
    profile: &mut Profile,
    entries: impl Iterator<Item = (usize, MethodCache)>,
    reason: usize,
) {
    let mut count = 0;
    for (site, entry) in entries {
        if let Some(target) = entry.target {
            count += 1;
            invalidated.insert(
                MethodCacheKey {
                    site,
                    shape: entry.shape,
                    proto: entry.proto,
                },
                InvalidatedMethod {
                    target,
                    reason: reason as u8,
                },
            );
        }
    }
    profile.method_cache_clear(reason, count);
}

impl Vm {
    #[cfg(feature = "profile-aggregate")]
    pub(in crate::vm) fn snapshot_method_caches(&mut self, reason: usize) {
        let Self {
            method:
                MethodSites {
                    caches: method_caches,
                    megamorphic: megamorphic_methods,
                    invalidated: invalidated_methods,
                    ..
                },
            profile,
            ..
        } = self;
        let entries = all_method_cache_entries(method_caches, megamorphic_methods);
        snapshot_method_cache_entries(invalidated_methods, profile, entries, reason);
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn snapshot_method_caches_for_atom(&mut self, atom: Atom, reason: usize) {
        let Self {
            method:
                MethodSites {
                    caches: method_caches,
                    megamorphic: megamorphic_methods,
                    invalidated: invalidated_methods,
                    ..
                },
            profile,
            ..
        } = self;
        let entries = all_method_cache_entries(method_caches, megamorphic_methods)
            .filter(|(_, entry)| entry.atom == atom);
        snapshot_method_cache_entries(invalidated_methods, profile, entries, reason);
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn snapshot_shadowed_method_caches(&mut self, object: Value, atom: Atom) {
        let Self {
            heap,
            method:
                MethodSites {
                    caches: method_caches,
                    megamorphic: megamorphic_methods,
                    invalidated: invalidated_methods,
                    ..
                },
            profile,
            ..
        } = self;
        let heap = &*heap;
        let entries = all_method_cache_entries(method_caches, megamorphic_methods)
            .filter(|(_, entry)| method_cache_shadowed_by(heap, *entry, object, atom));
        snapshot_method_cache_entries(invalidated_methods, profile, entries, 1);
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn method_cache_entry_count(&self) -> usize {
        self.method
            .caches
            .recorded()
            .flat_map(|entries| entries.iter())
            .filter(|entry| entry.target.is_some())
            .count()
            + self
                .method
                .megamorphic
                .iter()
                .map(|set| usize::from(set.len))
                .sum::<usize>()
    }

    #[cfg(feature = "profile-aggregate")]
    pub(in crate::vm) fn retain_live_gc_method_snapshots(&mut self) {
        let heap = &self.heap;
        let before = self.method.invalidated.len();
        self.method.invalidated.retain(|key, entry| {
            let proto_live = !key.proto.is_heap() || heap.is_live(key.proto);
            let env = match entry.target {
                CallTarget::User(_, _, env) => Some(env),
                CallTarget::Native(_) => None,
            };
            proto_live && env.is_none_or(|value| !value.is_heap() || heap.is_live(value))
        });
        self.profile.method_cache_dead_after_gc += (before - self.method.invalidated.len()) as u64;
    }

    #[cfg(feature = "profile-aggregate")]
    pub(super) fn profile_method_refill(
        &mut self,
        site: usize,
        shape: u32,
        proto: Value,
        target: CallTarget,
    ) {
        let invalidated = self
            .method
            .invalidated
            .remove(&MethodCacheKey { site, shape, proto });
        self.profile.method_cache_refill(
            invalidated.map(|entry| usize::from(entry.reason)),
            invalidated.is_some_and(|entry| entry.target == target),
        );
    }
}
