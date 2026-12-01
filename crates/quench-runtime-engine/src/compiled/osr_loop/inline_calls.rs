//! Inlining a loop's calls: each call whose callee runs in place in the region, with the setup that reads it and moves its arguments.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The state of one scan of a loop's calls: the frames admitted so far and the PCs they change.
struct InlineScan<'a, 'r> {
    header: u32,
    caller: &'r [WideInstruction],
    sites: &'r [FieldSite],
    live: &'r quench_runtime::compile::liveness::RegisterMasks,
    targets: BTreeSet<u32>,
    caller_registers: u16,
    caller_stored: quench_runtime::bitset::BitSet,
    captured: BTreeMap<Register, FieldPath>,
    resolve: &'r mut dyn FnMut(&[FieldUse], CalleeSource) -> Option<InlineCallee<'a>>,
    total: u32,
    calls: inlining::PcMap<inlining::Site<'a>>,
    dropped: inlining::PcMap<()>,
    setup: inlining::PcMap<u32>,
    rewritten: inlining::PcMap<WideInstruction>,
    checked_reads: inlining::PcMap<u32>,
}

/// Whether one of `caller`'s instructions writes `register`.
fn writes_in(caller: &[WideInstruction], register: Register) -> bool {
    caller
        .iter()
        .any(|instruction| instruction.defined_register() == Some(register))
}

/// The region of the loop from `header` to `backedge` with each `Call` in it inlined: the
/// call's callee (`resolve` of the cached field it is read from) runs in place, its registers
/// above the caller's, when it is a function of plain instructions whose every parameter is
/// a Number argument or an object a caller register holds unchanged, and the whole region
/// then is one the tier lowers.
///
/// The call's setup, from its callee's read to the call, is a straight run of `pure_setup`
/// instructions writing no register live at the read: leaving there resumes at the read,
/// which reruns them. The read itself and the moves of the object arguments drop out, so the
/// registers they write, which the setup's function may reuse otherwise, hold nothing for
/// the region. Leaving at a callee's instruction makes the callee's activation
/// (`LaneExit::Inlined`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_region<'a>(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[FieldSite],
    live: &quench_runtime::compile::liveness::RegisterMasks,
    header: u32,
    backedge: u32,
    resolve: &mut dyn FnMut(&[FieldUse], CalleeSource) -> Option<InlineCallee<'a>>,
) -> Option<LoopRegion> {
    let (start, end) = (header as usize, backedge as usize);
    (start <= end && end < decoded.len()).then_some(())?;
    let caller = &decoded[start..=end];
    let mut scan = InlineScan::new(function, caller, sites, live, header, resolve)?;
    for (offset, instruction) in caller.iter().copied().enumerate() {
        if quench_runtime::staged::calls(instruction.op()) {
            scan.scan_call(offset, instruction)?;
        }
    }
    (!scan.calls.is_empty()).then_some(())?;
    scan.admit(constants, backedge)
}

impl<'a, 'r> InlineScan<'a, 'r> {
    fn new(
        function: &Function,
        caller: &'r [WideInstruction],
        sites: &'r [FieldSite],
        live: &'r quench_runtime::compile::liveness::RegisterMasks,
        header: u32,
        resolve: &'r mut dyn FnMut(&[FieldUse], CalleeSource) -> Option<InlineCallee<'a>>,
    ) -> Option<Self> {
        let caller_registers = function.registers;
        let len = caller.len();
        let targets = caller
            .iter()
            .filter(|instruction| instruction.op().immediate_role() == ImmediateRole::JumpTarget)
            .map(|instruction| instruction.imm())
            .collect();
        let captured = receivers::captured(caller, live.get(header as usize)?);
        Some(Self {
            header,
            caller,
            sites,
            live,
            targets,
            caller_registers,
            caller_stored: inlining::stored_names(caller, sites),
            captured,
            resolve,
            total: u32::from(caller_registers),
            calls: inlining::PcMap::new(header, len),
            dropped: inlining::PcMap::new(header, len),
            setup: inlining::PcMap::new(header, len),
            rewritten: inlining::PcMap::new(header, len),
            checked_reads: inlining::PcMap::new(header, len),
        })
    }

    fn mask(&self, pc: u32) -> Option<RegisterSet> {
        self.live.get(pc as usize)
    }

    /// Admits the `Call` at `offset`, when its callee is one the region runs in place.
    fn scan_call(&mut self, offset: usize, instruction: WideInstruction) -> Option<()> {
        let pc = self.header + offset as u32;
        (instruction.result_flags() == 0
            && !instruction.direct_eval()
            && !instruction.parameter_eval())
        .then_some(())?;
        if writes_in(self.caller, instruction.register_b()) {
            self.named_callee(offset, instruction, pc)
        } else {
            self.register_callee(offset, instruction, pc)
        }
    }

    /// A callee the loop never writes: the closure the register holds at entry, which the VM
    /// checks at every native entry. Leaving in the call's setup, the straight run of pure
    /// moves before it, resumes at the run's first instruction.
    fn register_callee(
        &mut self,
        offset: usize,
        instruction: WideInstruction,
        pc: u32,
    ) -> Option<()> {
        let caller = self.caller;
        let header = self.header;
        let argc = ImmediateLayout::argument_count(instruction.imm());
        let window = ImmediateLayout::call_window_base(instruction.imm());
        let function_register = instruction.register_b();
        let receiver = instruction.register_c();
        (function_register < self.caller_registers
            && quench_runtime::compile::liveness::register_in(
                self.mask(header)?,
                usize::from(function_register),
            ))
        .then_some(())?;
        let start = (0..offset)
            .rev()
            .take_while(|index| pure_setup(caller[*index].op()))
            .last()
            .unwrap_or(offset);
        let resume = header + start as u32;
        let run = &caller[start..offset];
        setup_resumes(run, (resume, pc), self.mask(resume)?, &self.targets).then_some(())?;
        let (callee, reached) = inlining::admitted_callee(
            self.resolve,
            None,
            CalleeSource::Register(function_register),
            argc,
            self.sites,
        )?;
        let bound = inlining::bound_parameters(
            run,
            resume,
            window,
            &callee,
            &reached,
            &|register| writes_in(caller, register),
            &mut self.dropped,
        )?;
        self.mark_setup(resume, pc);
        let base = self.take_base(u32::from(callee.registers))?;
        let frame = InlineFrame {
            call: pc,
            callee: callee.callee,
            function: callee.function,
            callee_register: function_register,
            window,
            arguments: argc,
            result: instruction.result_register(),
            guard: InlineGuard::Register(function_register),
            receiver,
            base,
            registers: callee.registers,
            bound,
        };
        self.calls.insert(
            pc,
            inlining::Site {
                frame,
                callee_path: None,
                resume,
                window,
                result: instruction.result_register(),
                reached,
                callee,
            },
        );
        Some(())
    }

    /// A callee read from a register the loop writes: its last write before the call, in a straight run.
    fn named_callee(&mut self, offset: usize, instruction: WideInstruction, pc: u32) -> Option<()> {
        let caller = self.caller;
        let header = self.header;
        let argc = ImmediateLayout::argument_count(instruction.imm());
        let window = ImmediateLayout::call_window_base(instruction.imm());
        let function_register = instruction.register_b();
        let read_offset = (0..offset)
            .rev()
            .find(|index| caller[*index].defined_register() == Some(function_register))?;
        let read = header + read_offset as u32;
        let definition = caller[read_offset];
        let capture = (is_load_capture_row(definition)
            && definition.capture_depth() == 0
            && definition.result_flags() == 0)
            .then(|| definition.capture_slot());
        let mut callee_path = if capture.is_some() {
            None
        } else {
            Some(field_path(definition, self.sites, &BTreeMap::new())?)
        };
        let (receiver, resume_offset, checked) = self.receiver_read(
            read_offset,
            offset,
            instruction.register_c(),
            &mut callee_path,
        )?;
        let resume = header + resume_offset as u32;
        setup_resumes(
            &caller[resume_offset + 1..offset],
            (resume, pc),
            self.mask(resume)?,
            &self.targets,
        )
        .then_some(())?;
        let source = capture.map_or(CalleeSource::Path, CalleeSource::Capture);
        let (callee, reached) = inlining::admitted_callee(
            self.resolve,
            callee_path.as_ref(),
            source,
            argc,
            self.sites,
        )?;
        let first = read + 1;
        let bound = inlining::bound_parameters(
            &caller[read_offset + 1..offset],
            first,
            window,
            &callee,
            &reached,
            &|register| writes_in(caller, register),
            &mut self.dropped,
        )?;
        if !checked {
            self.dropped.insert(read, ());
        }
        self.mark_setup(resume, pc);
        let base = self.take_base(u32::from(callee.registers))?;
        let guard = capture.map_or(InlineGuard::Field(usize::MAX), InlineGuard::Capture);
        let frame = InlineFrame {
            call: pc,
            callee: callee.callee,
            function: callee.function,
            callee_register: function_register,
            window,
            arguments: argc,
            result: instruction.result_register(),
            guard,
            receiver,
            base,
            registers: callee.registers,
            bound,
        };
        let site = inlining::Site {
            frame,
            callee_path,
            resume,
            window,
            result: instruction.result_register(),
            reached,
            callee,
        };
        self.calls.insert(pc, site);
        Some(())
    }

    /// The register the call at `offset` reads its callee from, the offset its setup resumes at (`read_offset`, the callee's
    /// read, or where the receiver's own read is), and whether the region checks that read each iteration. A receiver the
    /// region writes is the call's own: a field read right before the callee's, which reads the callee from it
    /// (`this.m.am(…)`), and nothing else reads until the call, nor after it. The region gives that read a register of its
    /// own, holding the field's value (`held_registers`), and the setup resumes at it.
    fn receiver_read(
        &mut self,
        read_offset: usize,
        offset: usize,
        receiver: Register,
        callee_path: &mut Option<FieldPath>,
    ) -> Option<(Register, usize, bool)> {
        let caller = self.caller;
        let read = self.header + read_offset as u32;
        if writes_in(caller, receiver)
            && receivers::stored(caller, read_offset, receiver, self.sites, &|atom| {
                self.caller_stored.contains(atom as usize)
            })
        {
            self.checked_reads.insert(self.header + offset as u32, read);
            self.reroot_checked(read_offset, receiver, callee_path)?;
            Some((receiver, read_offset, true))
        } else if let Some((root, held)) = receivers::rerooted(
            caller,
            read_offset,
            receiver,
            &|register| writes_in(caller, register),
            callee_path.as_ref(),
            &self.captured,
        ) {
            callee_path.as_mut()?.root = root;
            Some((held, read_offset, false))
        } else if writes_in(caller, receiver) {
            let (fresh, own) = self.fresh_receiver(read_offset, offset, receiver, callee_path)?;
            Some((fresh, own, false))
        } else {
            Some((receiver, read_offset, false))
        }
    }

    /// The callee's path through a checked receiver: the receiver's own path, read at the instruction before its read.
    /// Native code checks the read each iteration, so the path is never an entry snapshot.
    fn reroot_checked(
        &self,
        read_offset: usize,
        receiver: Register,
        callee_path: &mut Option<FieldPath>,
    ) -> Option<()> {
        let caller = self.caller;
        let own = read_offset - 1;
        let receiver_path = field_path(caller[own], self.sites, &BTreeMap::new())?;
        let callee_path = callee_path.as_mut()?;
        (callee_path.root == FieldReceiver::Register(receiver)).then_some(())?;
        callee_path.root = receiver_path.root;
        callee_path.steps.splice(0..0, receiver_path.steps);
        Some(())
    }

    /// A receiver the region writes, read through its own field read, gets a fresh register: the field read moves to it
    /// (`rewritten`), and the callee's path reads through the receiver's path. Returns the register and the offset of the
    /// field read, which the setup resumes at.
    fn fresh_receiver(
        &mut self,
        read_offset: usize,
        offset: usize,
        receiver: Register,
        callee_path: &mut Option<FieldPath>,
    ) -> Option<(Register, usize)> {
        let caller = self.caller;
        let header = self.header;
        let pc = header + offset as u32;
        let callee_path = callee_path.as_mut()?;
        let own = read_offset.checked_sub(1)?;
        let receiver_path = field_path(caller[own], self.sites, &BTreeMap::new())?;
        (caller[own].defined_register() == Some(receiver)
            && receiver_path.root != FieldReceiver::Register(receiver)
            && callee_path.root == FieldReceiver::Register(receiver)
            && callee_path.steps.len() == 1
            && caller[read_offset + 1..offset]
                .iter()
                .all(|instruction| !mentions(*instruction, receiver, self.sites))
            && !quench_runtime::compile::liveness::register_in(
                self.mask(pc + 1)?,
                usize::from(receiver),
            ))
        .then_some(())?;
        let fresh = Register::try_from(self.total).ok()?;
        self.total += 1;
        self.rewritten.insert(
            header + own as u32,
            super::super::meaning_compiled::field_read_record(
                fresh,
                caller[own].b(),
                caller[own].c(),
                caller[own].imm(),
            ),
        );
        callee_path.root = receiver_path.root;
        callee_path.steps.splice(0..0, receiver_path.steps);
        Some((fresh, own))
    }

    /// Records that the setup PCs of the call at `pc` resume at `resume`.
    fn mark_setup(&mut self, resume: u32, pc: u32) {
        for setup_pc in resume..pc {
            self.setup.insert(setup_pc, resume);
        }
    }

    /// The first register of a callee of `registers` above the caller's, after the registers the admitted calls took.
    fn take_base(&mut self, registers: u32) -> Option<Register> {
        let base = Register::try_from(self.total).ok()?;
        self.total += registers;
        (self.total <= RegisterSet::BITS).then_some(())?;
        Some(base)
    }

    /// Lays out and emits the region with its admitted calls inlined, and admits it.
    fn admit(self, constants: &[Value], backedge: u32) -> Option<LoopRegion> {
        let InlineScan {
            header,
            caller,
            sites,
            live,
            caller_registers,
            captured,
            total,
            calls,
            dropped,
            setup,
            rewritten,
            checked_reads,
            ..
        } = self;
        let layout = inlining::layout(caller, header, &dropped, &calls, sites);
        (layout.length as usize <= MAX_REGION_INSTRUCTIONS).then_some(())?;
        let plan = inlining::Plan {
            header,
            backedge,
            caller,
            sites,
            live,
            calls: &calls,
            dropped: &dropped,
            setup: &setup,
            rewritten: &rewritten,
            layout: &layout,
        };
        let mut emission = inlining::Emission::new(plan);
        emission.run()?;
        let inlining::Emission {
            instructions,
            origins,
            masks,
            callee_captures,
            ..
        } = emission;
        let receivers = object_registers(&calls, &checked_reads, caller, header);
        let header_live = masks.first().copied();
        let masks = Some(std::rc::Rc::new(
            quench_runtime::compile::liveness::RegisterMasks::new(masks),
        ));
        let mut region = admit_region(
            instructions,
            total as usize,
            constants,
            sites,
            masks,
            header_live,
            header,
            &receivers,
            MethodCalls::Inliner,
            &|_| false,
        )
        .ok()?;
        // Dynamic receiver reads use the loop's caller registers and exact caller PCs. Keep
        // inlined regions on the established entry-snapshot contract until their multi-frame
        // recovery maps can represent per-iteration cache misses.
        if !region.dynamic_field_reads.is_empty() {
            return None;
        }
        // Each callee's field, which the entry reads and guards still holds it, read through
        // the region's held registers.
        let held: BTreeMap<Register, FieldPath> = region
            .held
            .iter()
            .map(|(register, (path, _))| (*register, path.clone()))
            .chain(captured)
            .collect();
        let defines = |register: Register| writes_in(caller, register);
        let frames = inlining::guarded_frames(
            calls,
            &checked_reads,
            &|register| held.get(&register),
            caller_registers,
            &defines,
            &mut region,
        )?;
        region.inlining = Some(Box::new(Inlining {
            origins,
            frames,
            callee_captures,
            caller_registers,
            latch: backedge,
        }));
        Some(region)
    }
}
