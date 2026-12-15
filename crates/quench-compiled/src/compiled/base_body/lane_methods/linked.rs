//! The linked base body of an AOT image: the lane method the system linker's placed code runs as (`of_linked_base`).

use super::*;
use quench_runtime::vm::engine_types::EntryFacts;
use quench_facts::call_facts::{Forget, ReturnFact};

#[quench_macros::ext(LaneMethodOps3)]
impl LaneMethod {
    /// The base body of an AOT image the system linker placed at `entry` (`aot_image::object`), of
    /// the lane body ABI as a b-jit body's (`base_region::function`), for a function of `registers`
    /// registers whose rows reach `scratch` past them. It inlines nothing and folds no Stable fact;
    /// its proven calls read the image's records (`BoundCalls`), and `invalidation` is the image's word.
    pub fn of_linked_base(
        entry: usize,
        registers: u16,
        scratch: usize,
        invalidation: Invalidation,
    ) -> Self {
        let entry = Self::linked_entry(entry);
        Self {
            entry_facts: EntryFacts::of(true),
            dependencies: super::lane_compile::LaneDependencies::of(std::iter::empty(), &[]),
            stable: StableFacts::default(),
            invalidation,
            returns: ReturnFact::forget(Forget::Imaged),
            _code: None,
            entry,
            resumes: crate::compiled::base_region::ResumeTable::empty(),
            recovery_space: Self::linked_recovery_space(scratch),
            fault_poll: false,
            names_shapes: false,
            exits: ExitTable::default(),
            certificate: quench_rows::residual::Certificate::exact(), scratch_width: 0,
            framed: true, caller_registers: registers, frame_reach: scratch,
            amortizes: true,
            calls: quench_runtime::vm::engine_types::BodyCalls::None,
            closed: false,
            _records: Vec::new(), constructors: Box::default(), inlined: Vec::new(),
            scalar: None, rows: None, realm_bound: false,
            proven: None, summary: None, withdrawn: Default::default(),
        }
    }

    /// The recovery space of a linked base body: its frames reach `scratch` past their registers.
    fn linked_recovery_space(scratch: usize) -> crate::compiled::lane_interface::LaneRecoverySpace {
        crate::compiled::lane_interface::recovery_space_reaching(crate::compiled::lane_interface::recovery_space_inlined(&[]), scratch)
    }

    /// The lane body entry of a base body placed behind `entry_body` in the object image.
    fn linked_entry(entry: usize) -> BodyEntry {
        // SAFETY: the object linker places the base body behind `entry_body`, of the lane body ABI.
        unsafe { std::mem::transmute::<usize, BodyEntry>(entry) }
    }
}
