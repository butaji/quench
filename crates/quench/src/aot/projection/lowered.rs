//! The functions and module cells of a lowered file, which the files lowered after it keep to call and read them
//! (`Image::lowered`): each declared function's declaration, signature and exits, and the cells' storage.
use super::function::Signature;
use super::module::FileUnit;
use super::statics::RootedData;
use quench_layers::engine::closed::Storage;
use quench_runtime::staged::exits::Exits;

/// A function of a lowered file that a file lowered after it may call (`Effect::External`): its declaration, its
/// signature, and its exits, which name whether a call of it may throw out of itself.
#[derive(Clone)]
pub(super) struct Declared {
    pub(super) number: u32,
    pub(super) signature: Signature,
    pub(super) exits: Exits,
}

/// What a lowered file keeps for the files that import from it: the data object holding its module cells, and the
/// storage that places each slot in it (`Storage::cell_place`), and its declared functions, indexed by function.
pub(super) struct LoweredCells {
    pub(super) cells: Option<RootedData>,
    pub(super) storage: Storage,
    pub(super) declared: Vec<Option<Declared>>,
}

/// Each declared function of `unit` with its exits, indexed by function (`LoweredCells::declared`).
pub(super) fn declarations(unit: &FileUnit<'_>) -> Vec<Option<Declared>> {
    unit.declared
        .iter()
        .zip(&unit.solved)
        .map(|(declared, solved)| {
            let (number, signature) = declared.clone()?;
            let exits = solved.as_ref()?.exits;
            Some(Declared { number, signature, exits })
        })
        .collect()
}

