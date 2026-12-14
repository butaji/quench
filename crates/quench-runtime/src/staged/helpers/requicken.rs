//! `requicken`: the chain's record rewrite (`=> requicken ROW, RULE`), one staged family with a body per
//! stage. The interpreter switches the lane record (`vm::rewrite::live`). A compiled stage never rewrites
//! words: its body leaves through its miss edge, and the interpreter performs the switch on the way back.
//! A stage that rewrites names its `Record` and chooses its body; there is no default body.

use crate::staged::{Concrete, Stage};
use crate::vm::engine_types::{Ip, LaneRow};
use crate::vm::rewrite::{self, Rule};

/// A lane record: the first record of the view holding it, and the record (`vm::rewrite::live`'s pair).
#[derive(Clone, Copy)]
pub struct LaneRecord {
    base: Ip,
    ip: Ip,
}

impl LaneRecord {
    /// # Safety
    /// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
    #[inline(always)]
    pub unsafe fn new(base: Ip, ip: Ip) -> Self {
        Self { base, ip }
    }
}

/// A stage that switches the row of a record it runs. A sub-trait, so a stage that cannot rewrite
/// has no impl and a chain naming `requicken` does not compile for it.
pub trait Requicken: Stage {
    /// The record this stage rewrites: a lane record for the interpreter, a site for a compiled stage.
    type Record: Copy;
    /// Switches `record` to `to`, justified by `rule`. `None` leaves through the stage's miss edge.
    fn requicken(
        &mut self,
        record: Self::Record,
        to: LaneRow,
        rule: Rule,
        miss: Self::Miss,
    ) -> Option<()>;
}

impl Requicken for Concrete {
    type Record = LaneRecord;

    #[inline(always)]
    fn requicken(&mut self, record: LaneRecord, to: LaneRow, rule: Rule, _miss: ()) -> Option<()> {
        // SAFETY: the `LaneRecord` contract, which the lane that built `record` holds.
        unsafe { rewrite::live(record.base, record.ip, to, rule) };
        Some(())
    }
}
