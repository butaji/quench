//! The module cells a solve exports (`project_exporting`). The files that import an exported cell call its closures
//! with any arguments, at any time after the body, so each round of the solve releases the cells to unknown code. The
//! cell's final value, and whether every normal exit of the body stores it, seed the files that import it.
use super::{
    Abstract, AbstractFrame, Calls, DecodeContext, ExportedCell, ModuleSeed, ResidualProgram, Slot, Solved, Stored,
    propagate, scalar_calls, scalarize,
};
use crate::staged::Allocation;
use crate::staged::abstract_modules::{ExportedFunction, transfer};
use crate::staged::program_set::ProgramSet;

impl Calls {
    /// What every normal exit of `body` stores (`normal_exit`): empty where no exit is reached.
    pub(super) fn exit_stores(&self, body: u32) -> &[Stored] {
        self.normal[body as usize].as_deref().unwrap_or(&[])
    }
}

/// `project_seeded`, which also releases the entry body's exported module cells (`exports`, the slots of its local
/// exports) to unknown code, and returns each one's final value (`ExportedCell`) for the files that import it.
#[cold]
pub fn project_exporting(
    stage: &mut Abstract,
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    entry: (u32, AbstractFrame),
    seeds: &[ModuleSeed],
    exports: &[u16],
) -> (Vec<Option<Solved>>, Vec<ExportedCell>) {
    project_exporting_set(stage, &ProgramSet::single(program, context), entry, seeds, exports)
}

/// `project_exporting` over the programs of `set`, solved as one closed world. Each body decodes under its own
/// file's context (`ProgramSet::context`).
#[cold]
pub fn project_exporting_set(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    entry: (u32, AbstractFrame),
    seeds: &[ModuleSeed],
    exports: &[u16],
) -> (Vec<Option<Solved>>, Vec<ExportedCell>) {
    let calls = Calls::new(set.function_count(), true);
    let (mut solved, cells) = propagate(stage, set, entry, calls, seeds, exports);
    scalarize::time_values(stage, set, &mut solved);
    stage.scalar_calls = stage.bare.is_some() && !stage.escaped() && scalar_calls(&solved);
    if stage.scalar_calls {
        scalarize::return_windows(&mut solved);
    }
    (solved, cells)
}

/// Releases the entry body's exported module cells to unknown code: an importing file calls them with any arguments,
/// at any time after the body. Each round releases their current values, so their closures are solved as called by
/// unknown code (`enter_released`) and the stores those closures make join the cells.
#[cold]
pub(super) fn release_exports(stage: &mut Abstract, entry: u32, exports: &[u16]) {
    let values: Vec<Slot> = exports
        .iter()
        .map(|&slot| stage.exported_value(entry, slot, false))
        .collect();
    stage.release(values);
}

/// The final value of each exported module cell of the entry body `entry`. A cell is stored only while `entry` is
/// the one activation the solve proves, and every normal exit of the body stores it (`exit_stores`). A cell holding
/// one closure names its function (`exported_function`).
pub(super) fn exported_cells(stage: &mut Abstract, calls: &Calls, entry: u32, exports: &[u16]) -> Vec<ExportedCell> {
    let once = stage.entered_once(entry);
    let normal = calls.exit_stores(entry);
    exports
        .iter()
        .map(|&slot| {
            let binding = stage.entry_binding(entry, slot);
            let stored = once && normal.contains(&Stored::Binding(binding));
            let value = stage.exported_value(entry, slot, stored);
            ExportedCell {
                slot,
                value,
                stored,
                function: exported_function(stage, calls, value),
            }
        })
        .collect()
}

/// The function `value` holds when it names exactly one site, a closure (`Allocation::Closure`), and what that
/// function returns. The returned value is the solve's own, so only its language type carries over (`transfer`).
fn exported_function(stage: &Abstract, calls: &Calls, value: Slot) -> Option<ExportedFunction> {
    let &[site] = stage.sites(value.value) else {
        return None;
    };
    let Allocation::Closure { function } = stage.allocation(site) else {
        return None;
    };
    Some(ExportedFunction {
        function,
        returned: transfer(calls.returned[function as usize]),
    })
}

/// Binds each seed of the entry body's module environment, and marks the slots it initialized in `frame`. A seed of an
/// external function binds its slot to a site of its own (`seed_external`).
pub(super) fn seed_entry(stage: &mut Abstract, frame: &mut AbstractFrame, entry: u32, seeds: &[ModuleSeed]) {
    for seed in seeds {
        let value = match seed.function {
            Some((file, exported)) => stage.seed_external(seed.slot, (file, exported)),
            None => seed.value,
        };
        let binding = stage.seed_slot(entry, seed.slot, value);
        if seed.stored {
            frame.remember(Stored::Binding(binding));
        }
    }
}
