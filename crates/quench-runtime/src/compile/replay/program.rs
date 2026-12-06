//! How a finished program's functions can be compiled again: its chunk state and its replay of each function.
use super::*;

impl ProgramReplay {
    /// What a program's first-call chunks read of its replay, which its kept form records
    /// (`bytecode::binary`): whether its stubs include arrows, and the next name-shared site.
    pub(crate) fn chunk_state(&self) -> (bool, u16) {
        (self.direct_stubs, self.chunk_name_sites.next.get())
    }

    /// The name-shared sites the load gave out (`Compiler::name_shared_cache_site`), as
    /// (store, atom, site), which a chunk's accesses of the same name take too.
    pub(crate) fn name_shared_entries(&self) -> Vec<(bool, u32, u16)> {
        let mut entries: Vec<_> = self
            .name_shared_sites
            .iter()
            .map(|(&(access, atom), &site)| {
                (access == super::super::NamedAccess::Store, atom, site)
            })
            .collect();
        entries.sort_unstable();
        entries
    }

    /// The replay of a program decoded from its kept form, for its first-call chunks alone:
    /// it replays no function (its records are encoded); its chunks share the load's
    /// name-shared sites, `name_shared` as (store, atom, site), and give out new ones from
    /// `next_site` on.
    pub(crate) fn for_chunks(
        specialized: bool,
        direct_stubs: bool,
        next_site: u16,
        name_shared: &[(bool, u32, u16)],
        typescript: bool,
    ) -> Self {
        Self {
            source_type: oxc_span::SourceType::script().with_typescript(typescript),
            root_strict: false,
            module_goal: false,
            lazy_bodies: Box::default(),
            checked_bodies: Box::default(),
            specialized,
            template_sites: 0,
            atoms: ProgramAtomIndex {
                atoms: hashbrown::HashTable::new(),
            },
            exits: Box::default(),
            functions: crate::dense_map::DenseMap::default(),
            name_shared_sites: Self::named_access_sites(name_shared).collect(),
            direct_stubs,
            chunk_name_sites: ChunkNameSites::new(next_site),
            #[cfg(feature = "verify-replay")]
            released: crate::dense_map::DenseMap::default(),
            views: ReplayViews::default(),
        }
    }

    /// The name-shared sites of `name_shared`, keyed by the access each one names.
    pub(super) fn named_access_sites(
        name_shared: &[(bool, u32, u16)],
    ) -> impl Iterator<Item = ((super::super::NamedAccess, u32), u16)> + '_ {
        name_shared.iter().map(|&(store, atom, site)| {
            let access = if store {
                super::super::NamedAccess::Store
            } else {
                super::super::NamedAccess::Load
            };
            ((access, atom), site)
        })
    }

    /// The ids of the functions a replay can compile.
    pub(crate) fn replayable(&self) -> impl Iterator<Item = u32> + '_ {
        self.functions.keys()
    }

    /// Whether the load checked the body of the function at `start` alone, with its early errors
    /// found by the semantic analysis (`checked_bodies`).
    pub(in crate::compile) fn checked_at_load(&self, start: u32) -> bool {
        self.checked_bodies.binary_search(&start).is_ok()
    }
}

impl std::fmt::Debug for ProgramReplay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProgramReplay")
            .field("functions", &self.functions.len())
            .finish_non_exhaustive()
    }
}
