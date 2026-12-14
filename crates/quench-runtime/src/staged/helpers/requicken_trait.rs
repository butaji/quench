//! The `Requicken` trait: a stage's record rewrite (`=> requicken ROW, RULE`). It names no interpreter type,
//! so every projection implements it: the interpreter switches the record (`requicken.rs`), and a compiled
//! stage (Emit, the stencil stage) never rewrites and leaves through its miss edge. The stencil build mounts
//! this file on its own (`quench-bjit/stencils/staged.rs`), so it stays free of `vm` and `bytecode` paths.

use crate::staged::Stage;

/// A stage that switches the row of a record it runs. Every projection implements it, so a chain naming
/// `requicken` compiles for every tier.
pub trait Requicken: Stage {
    /// The record this stage rewrites: a lane record for the interpreter, `()` for a compiled stage.
    type Record: Copy;
    /// The row a switch takes: the interpreter's `LaneRow`; a compiled stage names none.
    type Row;
    /// The rule a switch is justified by: the interpreter's `Rule`; a compiled stage names none.
    type Rule;
    /// Switches `record` to `to`, justified by `rule`. `None` leaves through the stage's miss edge.
    fn requicken(
        &mut self,
        record: Self::Record,
        to: Self::Row,
        rule: Self::Rule,
        miss: Self::Miss,
    ) -> Option<()>;
}
