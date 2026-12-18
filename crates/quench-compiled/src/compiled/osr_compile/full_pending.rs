//! Full Cranelift (`Depth::Full`, `u-jit`) loop-region compilation driver.

use super::*;
use crate::compiled::Refusal;

/// Starts background Cranelift compilation of `input`'s loop region, or returns `Err(Refusal::NoTier)`
/// synchronously when the loop is not yet eligible so the caller falls back immediately to `Depth::Stencil`.
pub fn loop_full_pending(input: LoopCompile<'_>) -> Result<PendingOsrRegion, Refusal> {
    let (snapshot, crossing, facts, _roots, _stable) = super::super::u_jit::admit_and_snapshot(&input)?;
    let header = input.region.header;
    let registers = input.program.function(input.function_id as usize).registers;
    let code = quench_runtime::vm::native_code::OffThread::start(snapshot, lower_snapshot);
    Ok(PendingOsrRegion {
        code,
        watch: Rc::new(quench_runtime::code_dependencies::PublishedCode::new(())),
        header,
        facts,
        crossing,
        resumes: super::super::base_region::ResumeTable::default(),
        entry_facts: quench_runtime::vm::engine_types::FrameFacts::default(),
        proven_entry: None,
        calls: None,
        directs: Vec::new(),
        call_frame: (registers, Invalidation::default()),
    })
}

fn lower_snapshot(snapshot: super::super::u_jit::LoopSnapshot) -> Option<LoopLowered> {
    super::super::u_jit::compile_snapshot(snapshot).map(|lowered| LoopLowered {
        plan: 0,
        stable: lowered.stable,
        roots: lowered.roots,
        clif: lowered.clif,
        rows: String::new(),
        certificate: quench_rows::residual::Certificate { exits: lowered.exits },
        code: lowered.code,
    })
}
