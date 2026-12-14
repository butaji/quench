//! The interpreter's specializations: the one registry its sites are stamped against and the one memo of the rows
//! it installed (`quench_rows::memo::Memo`). `Specializations::install` is the only way a quickened form is chosen:
//! a row is the memo's entry for `guard(fact, leaf)` under the site's stamp, admitted by the cost model and
//! generation-checked, and a change to the dependency it rests on evicts it (`retire`).

use crate::vm::engine_types::LaneRow;
use quench_rows::admission::{Admission, CodeBudget};
use quench_rows::lifecycle::{AffectedFrames, Change, Decline, Pending, Plan};
use quench_rows::memo::{Key, Memo};
use quench_rows::snapshot::Snapshot;
use quench_rows::{Combinator, Cost, Dependencies, Specialization};

/// A quickened form adds no code (its row is one of the staged rows) and costs one record write to install; it
/// saves its generic row's dispatch on the fact at least once.
const QUICKENED: Admission = Admission {
    remaining: 1,
    saving: Cost::ir(1),
    compile: Cost::ZERO,
    publish: Cost::ZERO,
    entry: Cost::ZERO,
    exit: Cost::ZERO,
    invalidation: Cost::ZERO,
    code: 0,
};
/// The code quickened forms may add: none, since every form's row is already compiled.
const NO_CODE: CodeBudget = CodeBudget(0);

/// The registry and the memo. Private fields: a row is installed only through `install`.
#[derive(Default)]
pub struct Specializations {
    registry: Dependencies,
    installed: Memo<LaneRow>,
}

impl Specializations {
    /// The registry a site's edge stamps its `Specialization` from (`quench_rows::specialization::observe`).
    pub fn registry(&self) -> &Dependencies {
        &self.registry
    }

    /// The row `specialization` quickens `combinator` to: the memo's live entry, or the one `build` specializes from
    /// the snapshot of the specialization's proof; `None` where it declines, the model refuses it, or it is stale.
    pub fn install<F>(
        &mut self,
        specialization: &Specialization,
        combinator: Combinator,
        build: impl FnOnce(&Snapshot) -> Result<Plan<Pending, LaneRow>, Decline<F>>,
    ) -> Option<LaneRow> {
        let snapshot = Snapshot::new(vec![], vec![], vec![], vec![specialization.proof()]);
        let key = Key::new(combinator, vec![specialization.stamp()]);
        let mut budget = NO_CODE;
        self.installed
            .get_or_specialize(&mut self.registry, &QUICKENED, &mut budget, key, || build(&snapshot))
            .ok()
            .map(|entry| *entry.residual())
    }

    /// Retires every installed row resting on `change`'s dependency: the frames the engine requickens generic.
    pub fn retire(&mut self, change: &Change) -> AffectedFrames {
        self.installed.retire(&mut self.registry, change)
    }
}
