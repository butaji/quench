//! The emitter's tables over a program's pcs, made once when an emitter starts: each lookup the
//! emitter makes indexes one of them, so none scans the program.
use crate::staged::machine::Staged;
use super::RegexpMachine;
use quench_bjit::regexp::RESUME_KINDS;
use quench_regexp::backtrack::Inst;
use quench_regexp::backtrack::native::NativePlan;

pub(super) struct PcTables<M: RegexpMachine> {
    /// Each instruction's block, by its pc.
    pub(super) instructions: Vec<M::Block>,
    /// Each lookahead's mark, by the lookahead's pc: the stack address its body runs above.
    /// Declared on first use.
    pub(super) marks: Vec<Option<M::Variable>>,
    /// The lookahead whose body ends at each end pc (`Inst::Look::end`), the first one wins.
    pub(super) looks_ending: Vec<Option<u32>>,
    /// Each resume's index in the emitter's resume list, by its slot (`Resume::kind_and_pc`).
    pub(super) resume_slots: Vec<Option<usize>>,
}

impl<M: RegexpMachine> PcTables<M> {
    /// Made before any code is built, so forward jumps have targets. This is the emitter's
    /// first creation, once per compiled search, never per match: the one place its tables
    /// allocate.
    #[cold]
    pub(super) fn new(plan: &NativePlan, b: &mut M) -> Self {
        let count = plan.insts.len();
        let mut looks_ending = vec![None; count + 1];
        for (look, inst) in plan.insts.iter().enumerate() {
            if let Inst::Look { end, .. } = inst {
                looks_ending[*end as usize].get_or_insert(look as u32);
            }
        }
        Self {
            instructions: plan.insts.iter().map(|_| b.new_block(Staged::WITNESS)).collect(),
            marks: vec![None; count],
            looks_ending,
            resume_slots: vec![None; RESUME_KINDS * count],
        }
    }
}
