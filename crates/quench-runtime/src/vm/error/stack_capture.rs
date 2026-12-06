//! The call sites an error or `Error.captureStackTrace` records from the live frames: the VM
//! frames and, while a native runs beside a lane's activations, those activations read from the
//! lane's frame walk (`Vm::lane_stack_sites`, frame-switches.md §5) without making them frames.

use super::*;

/// One frame as a stack capture reads it: what `source_site_record` and the capture's trimming
/// read of a VM frame (`FrameSite::of`), or of a lane activation as the frame its
/// materialization would push (`Vm::lane_stack_sites`).
#[derive(Clone, Copy)]
pub struct FrameSite {
    pub program: ProgramId,
    pub function: u32,
    pub context: CallContext,
    pub this: Value,
    /// The pc of the instruction it is paused at (`Frame::source_instruction_pc`).
    pub pc: usize,
    pub source_field: Option<(usize, crate::bytecode::FieldPart)>,
}

impl FrameSite {
    /// A VM frame's site.
    #[inline]
    pub(in crate::vm) fn of(frame: &Frame) -> Self {
        Self {
            program: frame.program,
            function: frame.function,
            context: frame.context,
            this: frame.this,
            pc: frame.source_instruction_pc(),
            source_field: frame.source_field,
        }
    }
}

impl Vm {
    /// The field site a frame of `function` of `program` paused at the call record `pc` reads
    /// from, where that record is a nested read (`FieldLookup::Site`) whose last read's getter
    /// is the call: the general loop's caller carries it while the getter runs
    /// (`Vm::with_field_source`). A frame a lane activation's caller became, or the walk's site
    /// of one, carries it from here, so the getter's caller reads the same position.
    pub fn called_field_source(
        &self,
        program: ProgramId,
        function: u32,
        pc: usize,
    ) -> Option<(usize, crate::bytecode::FieldPart)> {
        let code = self.program_state.programs.residual(program)?;
        let site = code.function_get(function as usize)?.nested_read_site(pc)?;
        Some((site, code.field_sites.get(site)?.last_read_part()))
    }

    /// A VM frame's site (`FrameSite::of`): a frame paused at a call record (`pc_is_resume`)
    /// that names no field site of its own takes the one its call reads from
    /// (`called_field_source`). The general loop's frames run a nested read's getter with the
    /// field site set and their pc published unresumed, so only the frames lane activations
    /// became take it here.
    pub(in crate::vm) fn frame_site(&self, frame: &Frame) -> FrameSite {
        let mut site = FrameSite::of(frame);
        if frame.pc_is_resume && site.source_field.is_none() {
            site.source_field = self.called_field_source(site.program, site.function, site.pc);
        }
        site
    }
}

/// The frames a stack capture reads, by depth: the VM frames below `based`, the root frame
/// (paused at `root_pc` when there is one) and the lane's activations above the VM frames.
struct CapturedFrames {
    based: usize,
    root_pc: Option<usize>,
    lane_sites: Vec<FrameSite>,
}

impl CapturedFrames {
    /// The frame at `depth`.
    fn site_at(&self, vm: &Vm, depth: usize) -> FrameSite {
        if let Some(site) = depth
            .checked_sub(self.based)
            .map(|above| self.lane_sites[above])
        {
            return site;
        }
        if depth + 1 == self.based
            && let Some(pc) = self.root_pc
        {
            // The root frame, paused at its call of the outermost activation (or at the
            // deferred call), as `resume_caller_frame` / `resume_deferred_caller` resume it.
            let mut site = FrameSite::of(&vm.call_stack.frames[depth]);
            site.pc = pc;
            site.source_field = site
                .source_field
                .or_else(|| vm.called_field_source(site.program, site.function, pc));
            return site;
        }
        vm.frame_site(&vm.call_stack.frames[depth])
    }
}

/// The state of a stack capture's walk from the innermost frame outwards.
struct CaptureWalk {
    limit: usize,
    records: Vec<CallSiteRecord>,
    source: Option<crate::bytecode::ProgramSource>,
    source_captured: bool,
    /// Whether the walk is at or past the constructor that trims the stack.
    constructor_found: bool,
    hide_identity: bool,
    /// The native frames of `Vm::native_stack_frames` the walk has passed, counted from its end.
    native_taken: usize,
}

/// The record of a native frame named `name`, which hides its identity and receiver.
fn native_frame_record(name: &str) -> CallSiteRecord {
    CallSiteRecord {
        location: CallSiteLocation::Native,
        name: CallSiteName::Static(JsString::from_str(name)),
        this_value: Value::UNDEFINED,
        hide_identity: true,
        is_constructor: false,
        eval_origin: None,
    }
}

impl CaptureWalk {
    /// The walk of up to `limit` records over `depths` frames, past the trimming constructor
    /// already when `constructor_found`.
    fn new(limit: usize, depths: usize, constructor_found: bool) -> Self {
        Self {
            limit,
            records: Vec::with_capacity(depths.min(limit)),
            source: None,
            source_captured: false,
            constructor_found,
            hide_identity: false,
            native_taken: 0,
        }
    }

    /// Records the native frames above `depth` that the walk has not passed yet.
    fn push_native_frames_above(&mut self, vm: &Vm, depth: usize) {
        let frames = &vm.call_stack.native_stack_frames;
        while self.records.len() < self.limit
            && self.native_taken < frames.len()
            && frames[frames.len() - 1 - self.native_taken].0 > depth
        {
            let (_, name) = &frames[frames.len() - 1 - self.native_taken];
            self.native_taken += 1;
            if self.constructor_found {
                self.records.push(native_frame_record(name));
            }
        }
    }

    /// Records the native frames the walk has not passed once every depth is walked, up to the
    /// limit.
    fn push_remaining_native_frames(&mut self, vm: &Vm) {
        let remaining = &vm.call_stack.native_stack_frames
            [..vm.call_stack.native_stack_frames.len() - self.native_taken];
        for (_, name) in remaining
            .iter()
            .rev()
            .take(self.limit.saturating_sub(self.records.len()))
        {
            self.records.push(native_frame_record(name));
        }
    }

    /// Walks the frame at `depth`, recording its source call site when the capture shows it.
    fn visit_frame(
        &mut self,
        vm: &mut Vm,
        frames: &CapturedFrames,
        depth: usize,
        constructor_frame: Option<usize>,
    ) {
        let frame = frames.site_at(vm, depth);
        // A Script root has no exposed callee identity, but its compiler
        // source position is still a visible stack frame. Synthetic helper
        // activations remain hidden.
        if frame.context == CallContext::Internal && frame.function != ROOT_FUNCTION_ID {
            return;
        }
        let Some(residual) = vm.program_state.programs.get(frame.program) else {
            return;
        };
        let Some(function) = residual.function_get(frame.function as usize) else {
            return;
        };
        self.hide_identity |= function.strict;
        if !self.constructor_found {
            self.constructor_found = constructor_frame == Some(depth);
            return;
        }
        if let Some((mut record, module)) = vm.source_site_record(frame, self.hide_identity) {
            if !self.source_captured {
                self.source_captured = true;
                // Share immutable compiler text, not a copied line per Error.
                // Captured positions remain valid after its Script is collected.
                self.source.clone_from(&residual.source);
            }
            Vm::map_call_site_source(&mut *vm.core.host, &mut record, module);
            self.records.push(record);
        }
    }
}

impl Vm {
    /// The call sites `Error.captureStackTrace` records, trimmed through `constructor_opt`
    /// when it is a function on the stack, up to `Error.stackTraceLimit`. While a native runs
    /// beside a lane's activations, they are read from the frame walk, the root frame paused at
    /// its call of the outermost (`lane_stack_sites`); where the walk declines, they become
    /// frames first, as before.
    pub(super) fn captured_stack_data(&mut self, constructor_opt: Value) -> StackData {
        let trim_constructor =
            constructor_opt != Value::UNDEFINED && self.is_function(constructor_opt);
        let capture_limit = self.error_stack_trace_limit();
        let limit = capture_limit.unwrap_or(0);
        let frames = self.captured_frames(limit);
        let depths = if limit == 0 {
            0
        } else {
            frames.based + frames.lane_sites.len()
        };
        let walk =
            self.walk_captured_stack(&frames, limit, depths, trim_constructor, constructor_opt);
        match capture_limit {
            Some(_) => StackData::Captured {
                records: walk.records,
                source: walk.source,
            },
            None => StackData::Formatted(Value::UNDEFINED),
        }
    }

    /// Walks the frames of a capture of up to `limit` call sites, `depths` deep, trimmed through
    /// `constructor_opt` when `trim_constructor` and that function is on the stack.
    fn walk_captured_stack(
        &mut self,
        frames: &CapturedFrames,
        limit: usize,
        depths: usize,
        trim_constructor: bool,
        constructor_opt: Value,
    ) -> CaptureWalk {
        // V8's Error.captureStackTrace only trims through constructorOpt when
        // that function is present in the current stack. Async continuations
        // commonly resume after the requested function has left the active
        // stack (for example assert.rejects); in that case retain the full
        // stack instead of dropping every frame.
        let constructor_frame = trim_constructor
            .then(|| self.constructor_frame_depth(frames, depths, constructor_opt))
            .flatten();
        let mut walk = CaptureWalk::new(
            limit,
            depths,
            !trim_constructor || constructor_frame.is_none(),
        );
        for depth in (0..depths).rev() {
            walk.push_native_frames_above(self, depth);
            if walk.records.len() >= limit {
                break;
            }
            walk.visit_frame(self, frames, depth, constructor_frame);
        }
        if walk.constructor_found {
            walk.push_remaining_native_frames(self);
        }
        walk
    }

    /// The frames a capture of up to `limit` call sites reads. No frame is read where none is
    /// recorded: the activations stay as they are.
    fn captured_frames(&mut self, limit: usize) -> CapturedFrames {
        let lane = if limit == 0 {
            None
        } else {
            self.lane_stack_sites()
        };
        if lane.is_none() && limit != 0 {
            self.materialize_deferred_lane();
        }
        let based = self.call_stack.frames.len();
        let (root_pc, lane_sites) =
            lane.map_or((None, Vec::new()), |lane| (lane.root_pc, lane.sites));
        CapturedFrames {
            based,
            root_pc,
            lane_sites,
        }
    }

    /// The innermost of the `depths` frames whose callee is `constructor_opt`.
    fn constructor_frame_depth(
        &self,
        frames: &CapturedFrames,
        depths: usize,
        constructor_opt: Value,
    ) -> Option<usize> {
        (0..depths)
            .rev()
            .find(|&depth| frames.site_at(self, depth).context.callable() == Some(constructor_opt))
    }
}
