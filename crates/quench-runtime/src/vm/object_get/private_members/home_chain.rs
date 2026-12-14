//! The search for the home object of a private name along the environment chain, and its memo.

use crate::heap::EnvironmentRead;
use super::*;

impl Vm {
    /// The search of `private_name_home` along the environment chain from `start`: an
    /// eval-introduced private binding answers first, else the first visible class home that
    /// declares `atom`, which is memoized for `key`.
    pub(super) fn private_home_in_chain(
        &mut self,
        p: &ResidualProgram,
        start: Value,
        frame_function: u32,
        key: PrivateHomeKey,
        atom: Atom,
    ) -> Option<Value> {
        let private_home_binding = self.private_home_binding_atom(atom);
        let home_atoms = Self::super_home_atoms(p, frame_function);
        let mut environment = start;
        let mut homes = Vec::with_capacity(home_atoms.len());
        while let Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            slots,
            scope,
        }) = self.heap.environment(environment)
        {
            if let Some(home) = self.dynamic_private_home(environment, private_home_binding)? {
                return Some(home);
            }
            if *function != u32::MAX {
                self.push_visible_homes(
                    environment,
                    p,
                    self.heap.scope_view(*scope).program(),
                    *function,
                    self.heap.environment_runs.len(*slots),
                    &home_atoms,
                    &mut homes,
                )?;
            }
            environment = *parent;
        }
        self.memoize_private_home(key, homes, atom)
    }

    /// The latest eval-introduced private home that environment `environment` binds for
    /// `private_home_binding`. Outer `None` where the environment has no dynamic bindings.
    fn dynamic_private_home(
        &self,
        environment: Value,
        private_home_binding: Atom,
    ) -> Option<Option<Value>> {
        let dynamic_bindings = self.heap.environment_bindings(environment)?;
        Some(
            dynamic_bindings
                .iter()
                .rev()
                .find(|(binding, _)| *binding == private_home_binding)
                .map(|(_, home)| *home),
        )
    }

    /// The first of `homes` that declares private name `atom`, memoized for `key`.
    fn memoize_private_home(
        &mut self,
        key: PrivateHomeKey,
        homes: Vec<(Atom, Value)>,
        atom: Atom,
    ) -> Option<Value> {
        let home = homes.into_iter().map(|(_, home)| home).find(|home| {
            self.has_private_name(
                *home,
                PrivateBrand {
                    home: *home,
                    name: atom,
                },
            )
        })?;
        // Eval-introduced private bindings live only in environments made for that eval, so
        // a cached chain never gains a nearer one.
        self.private.homes.insert(key, home);
        Some(home)
    }

    /// The super-home binding atoms of the function `function` and its parents, each once.
    fn super_home_atoms(p: &ResidualProgram, function: u32) -> Vec<Atom> {
        let mut function = Some(function);
        let mut home_atoms = Vec::new();
        while let Some(id) = function
            && let Some(metadata) = p.function_get(id as usize)
        {
            if let Some(atom) = metadata.super_home_atom
                && !home_atoms.contains(&atom)
            {
                home_atoms.push(atom);
            }
            function = metadata.parent;
        }
        home_atoms
    }

    /// Adds to `homes` the home each of `home_atoms` and the function's visible home bindings
    /// names in the environment `environment`, with `slot_count` slots, unless one is listed. The
    /// bindings are read from `program` (the environment's own program), or else from `p`.
    fn push_visible_homes(
        &self,
        environment: Value,
        p: &ResidualProgram,
        program: Option<u32>,
        function: u32,
        slot_count: usize,
        home_atoms: &[Atom],
        homes: &mut Vec<(Atom, Value)>,
    ) -> Option<()> {
        let owner = program.and_then(|program| {
            self.programs
                .get(super::super::program_store::ProgramId::from_raw(program))
        });
        let owner = owner.as_deref().unwrap_or(p);
        let visible_homes = owner
            .function_get(function as usize)
            .into_iter()
            .flat_map(|metadata| metadata.local_atoms.iter().copied())
            .filter(|atom| {
                self.atom_name(*atom)
                    .starts_with(crate::bytecode::HOME_BINDING_PREFIX)
            })
            .collect::<Vec<_>>();
        for atom in home_atoms.iter().chain(&visible_homes) {
            if homes.iter().any(|(candidate, _)| candidate == atom) {
                continue;
            }
            if let Some(slot) = self
                .local_binding_slot(owner, function, *atom)
                .filter(|slot| *slot < slot_count)
            {
                homes.push((*atom, self.heap.environment_slot(environment, slot)?));
            }
        }
        Some(())
    }
}
