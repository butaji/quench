//! The module cells a solve exports (`project_exporting`). The files that import an exported cell call its closures
//! with any arguments, at any time after the body, so each round of the solve releases the cells to unknown code. The
//! cell's final value, and whether every normal exit of the body stores it, seed the files that import it.
use super::{
    Abstract, AbstractFrame, Calls, DecodeContext, ExportedCell, ModuleSeed, ResidualProgram, Slot, Solved, Stored,
    propagate, scalar_calls, scalarize,
};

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
    let calls = Calls::new(program.functions.len(), true);
    let (mut solved, cells) = propagate(stage, program, context, entry, calls, seeds, exports);
    scalarize::time_values(stage, program, &mut solved);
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
/// the one activation the solve proves, and every normal exit of the body stores it (`normal`).
pub(super) fn exported_cells(
    stage: &mut Abstract,
    entry: u32,
    exports: &[u16],
    normal: &[Stored],
) -> Vec<ExportedCell> {
    let once = stage.entered_once(entry);
    exports
        .iter()
        .map(|&slot| {
            let binding = stage.entry_binding(entry, slot);
            let stored = once && normal.contains(&Stored::Binding(binding));
            ExportedCell {
                slot,
                value: stage.exported_value(entry, slot, stored),
                stored,
            }
        })
        .collect()
}
