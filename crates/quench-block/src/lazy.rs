//! Lazy blocks are `quench_stack::lazy` blocks whose state the arena keeps (`Holds`): loading
//! deferred code and specializing a block to facts are the same on-demand step, and a retired
//! residual is a block gone cold again.

use std::marker::PhantomData;

use quench_lattice::reactive::Dependent;
use quench_stack::lazy::{Block, Holds, Phase};

use crate::{Arena, Language, LazyId, Source};

/// A program's arena with the language that loads and specializes its blocks.
pub struct Session<'a, L: Language> {
    pub arena: &'a mut Arena<L>,
    pub language: &'a L,
}

/// The lazy block kind of the new core.
pub struct Deferred<L>(PhantomData<L>);

impl<L: Language> Block for Deferred<L> {
    type Source = LazyId;
    type Ready = ();
    type Ctx<'c>
        = (&'c mut Arena<L>, &'c L)
    where
        Self: 'c;
    type Error = L::Error;

    fn materialize(lazy: &LazyId, (arena, language): Self::Ctx<'_>) -> Result<(), L::Error> {
        let index = lazy.0 as usize;
        let built = match arena.sources[index].clone() {
            Source::Load(source) => language.load(&source, arena)?,
            Source::Specialize { block, facts } => {
                let (residual, deps) = language.specialize(arena, block, &facts)?;
                arena.graph.subscribe(&deps, Dependent(lazy.0));
                residual
            }
        };
        arena.resolved[index] = Some(built);
        Ok(())
    }
}

impl<L: Language> Holds<Deferred<L>> for Session<'_, L> {
    fn phase(&self, lazy: &LazyId) -> Phase {
        self.arena.phases[lazy.0 as usize]
    }

    fn set_phase(&mut self, lazy: &LazyId, phase: Phase) {
        self.arena.phases[lazy.0 as usize] = phase;
    }

    fn ctx(&mut self) -> (&mut Arena<L>, &L) {
        (self.arena, self.language)
    }
}
