//! Vm dispatch: row execution.

use super::*;

#[path = "row_execution/runners.rs"]
mod runners;

impl Vm {
    #[quench_macros::operation_semantics(resolve_step_operation)]
    #[inline(always)]
    pub fn step(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        match i.op() {
            _ => return self.step_unlisted(p, f, i, pc, allow_inline_calls),
        }
    }

    /// Runs `operation`, decoded from `i` at resume PC `pc`, as its staged row on the running frame
    /// `f` (`InterpreterFrame::step_row`). A taken jump sets `pc`, and a back-edge jump publishes its
    /// PC and checks for a due collection.
    #[inline(never)]
    // HAND-WRITTEN [Operation Jump]
    // Why: checks row admission by hand, then steps the frame for the decoded operation with the jump row path.
    // Delete by: the admission gate should be a staged row query (staged/admission.rs) and the step should go through the staged step only.
    pub(super) fn run_row(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
        operation: crate::staged::Operation<u64, ()>,
    ) -> RowRun {
        if !self.row_admitted(p, f, operation) {
            return RowRun::Declined;
        }
        let run = InterpreterFrame::step_row(
            self as *mut Self,
            p,
            f,
            *pc,
            allow_inline_calls,
            i,
            operation,
        );
        self.follow_row_edge(p, f, i, pc, operation, run)
    }

    /// The PC a row's run leaves: a branch table's entry, or the target of a taken jump, which a back
    /// edge publishes for a collection.
    fn follow_row_edge(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        operation: crate::staged::Operation<u64, ()>,
        run: RowRun,
    ) -> RowRun {
        use crate::staged::{Edge, Operation};
        // A branch table's entry: `pc` names the table's first entry, and the entry its selector picks lies that far on
        // (`branch_table_case`).
        if let RowRun::Done(Edge::Entry(entry)) = run {
            *pc += entry as usize;
        }
        if matches!(run, RowRun::Done(Edge::Target)) {
            *pc = i.jump_target() as usize;
            if matches!(operation, Operation::Jump) {
                // The target is the next instruction to run, so a collection scans the roots
                // live before it: a resume PC would name the instruction before the target,
                // an unrelated one whose liveness can drop registers the target reads.
                self.call_stack.frames[f].pc = *pc;
                self.call_stack.frames[f].pc_is_resume = false;
                self.maybe_collect(p);
            }
        }
        run
    }

    /// The staged row `i` decodes to under `context`: a general row, a name load (under no context:
    /// its proof is the frame's), or the lane's suspension and string-case rows.
    #[inline(always)]
    pub(in crate::vm) fn decode_row(
        i: WideInstruction,
        context: crate::staged::DecodeContext<'_>,
    ) -> Option<crate::staged::Operation<u64, ()>> {
        crate::staged::Operation::<u64, ()>::decode(i, context)
            .or_else(|| crate::staged::Operation::<u64, ()>::decode_load_name(i, ()))
            .or_else(|| crate::staged::Operation::<u64, ()>::decode_lane(i))
    }

    /// Whether the staged row `operation` may run on frame `f`: the checked local rows need the
    /// frame's slots to be its own (`Function::has_plain_locals`); every other row is admitted.
    #[inline(always)]
    // HAND-WRITTEN [Operation InitializeLocal; Operation LoadLocalChecked; Operation StoreLocalChecked; dispatches per opcode or row]
    // Why: matches the LoadLocalChecked, StoreLocalChecked and InitializeLocal operations to decide if locals are plain.
    // Delete by: a plain-locals edge fact minted at publish replaces this per-operation check.
    pub(in crate::vm) fn row_admitted(
        &self,
        p: &ResidualProgram,
        f: usize,
        operation: crate::staged::Operation<u64, ()>,
    ) -> bool {
        match operation {
            crate::staged::Operation::LoadLocalChecked { .. }
            | crate::staged::Operation::StoreLocalChecked { .. }
            | crate::staged::Operation::InitializeLocal { .. } => {
                let function = self.call_stack.frames[f].function;
                p.function(function as usize)
                    .has_plain_locals(function == super::super::ROOT_FUNCTION_ID)
            }
            _ => true,
        }
    }

    /// `i` decoded under `context` and run as its staged row (`run_row`). The fast prelude already
    /// decoded this instruction and tried its row where it declined (`pending_row`): the arm runs its
    /// miss path without decoding or trying the row again.
    #[inline(always)]
    pub(super) fn step_row_of(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
        context: crate::staged::DecodeContext<'_>,
    ) -> RowRun {
        if self.call_stack.pending_row.take().is_some() {
            return RowRun::Declined;
        }
        // A record that writes `this` other than a read is the miss path's; a read's store into `this` is `run_row_completed`'s.
        if i.writes_current_this() && !i.op().traits().has(crate::bytecode::Traits::FIELD_LEAF) {
            return RowRun::Declined;
        }
        match Self::decode_row_completed(i, context) {
            Some((operation, completes)) => {
                self.run_row_completed(p, f, i, pc, allow_inline_calls, operation, completes)
            }
            None => RowRun::Declined,
        }
    }

    /// The staged row `i` decodes to under `context`, and the result flags it completes its frame by
    /// (`Operation::decode_completed`). A record whose opcode takes no result flags decodes as `decode_row` does.
    #[inline(always)]
    pub(super) fn decode_row_completed(
        i: WideInstruction,
        context: crate::staged::DecodeContext<'_>,
    ) -> Option<(crate::staged::Operation<u64, ()>, crate::bytecode::Register)> {
        if i.result_flags() == 0 || i.op().result_layout().allowed_flags() == 0 {
            return Self::decode_row(i, context).map(|operation| (operation, 0));
        }
        // Every decoder the row takes (`decode_row`: the general one, a name load, the lane's), over the record without its flags.
        let (plain, flags) = crate::staged::Operation::<u64, ()>::completion_split(i)?;
        Self::decode_row(plain, context).map(|operation| (operation, flags))
    }

    /// Runs `operation` as its staged row, then completes the frame as the record asks: a return of the
    /// value the row wrote to its result register, or the numeric local the result writes.
    #[inline(always)]
    pub(super) fn run_row_completed(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
        operation: crate::staged::Operation<u64, ()>,
        completes: crate::bytecode::Register,
    ) -> RowRun {
        // A numeric local target names a local slot, not a register: the plain row writes its result to the
        // register of that index, which holds another value (a hoisted closure in TypeScript's checker), so the
        // register is put back once the local has the result.
        let kept = i.numeric_local_target().map(|local| self.read(f, local));
        // A read that writes `this` pushes no getter: its value is stored to `this` once it is read.
        let run = self.run_row(
            p,
            f,
            i,
            pc,
            allow_inline_calls && !i.writes_current_this(),
            operation,
        );
        if matches!(run, RowRun::Done(_)) && (completes != 0 || kept.is_some()) {
            return self.complete_row_run(p, f, i, completes, kept, run);
        }
        run
    }

    /// The completion a finished row's record asks for: a store into `this`, a return of the value the
    /// row wrote to its result register, or the numeric local the result writes.
    #[cold]
    #[inline(never)]
    fn complete_row_run(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        completes: crate::bytecode::Register,
        kept: Option<Value>,
        run: RowRun,
    ) -> RowRun {
        if completes & crate::bytecode::SET_THIS_REGISTER != 0 {
            if let Err(error) = self.store_field_sink(p, f, i) {
                return RowRun::Stop(Err(error));
            }
        }
        if completes & crate::bytecode::RETURN_REGISTER != 0 {
            return RowRun::Stop(Ok(StepResult::Return(self.read(f, i.result_register()))));
        }
        if let Some(local) = i.numeric_local_target() {
            let value = self.read(f, i.result_register());
            self.call_stack.frames[f].locals[local as usize] = value;
            if let Some(kept) = kept {
                self.write(f, local, kept);
            }
            self.core.profile.virtual_opcode(
                self.call_stack.frames[f].program.raw(),
                crate::staged::STORE_LOCAL_PLAIN_ROW as usize,
            );
        }
        run
    }

    /// The call site of frame `f` resuming at `pc`.
    fn frame_call_site(&self, f: usize, pc: usize) -> super::super::call_out::CallSite {
        super::super::call_out::CallSite {
            owner: VarOwner::Frame(f),
            function: self.call_stack.frames[f].function,
            resume: pc,
        }
    }

    /// An opcode with no arm of its own in `step`, run as its catalog runner (`RUNNERS`): one table
    /// load, then one match.
    #[inline(never)]
    pub(super) fn step_unlisted(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        match RUNNERS[i.op() as usize] {
            Runner::Nop => Ok(StepResult::Continue),
            Runner::RegisterRow => self.register_row_step(p, f, i, pc, allow_inline_calls),
            // A suspension runs its suspension row on the frame (`staged_suspend`).
            Runner::Suspend => {
                let site = self.frame_call_site(f, *pc);
                self.staged_suspend(p, site, i, pc)
            }
            Runner::RowOnly => self.run_row_only(p, f, i, pc, allow_inline_calls),
            Runner::RowThenGeneralBinary => {
                self.run_row_then_general_binary(p, f, i, pc, allow_inline_calls)
            }
            Runner::Call => self.run_call_record(p, f, i, pc, allow_inline_calls),
            runner => self.step_unlisted_rest(p, f, i, pc, allow_inline_calls, runner),
        }
    }

    /// A record the Wasm step runs, or that this build answers as unavailable.
    fn step_wasm_or_unavailable(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
    ) -> Result<StepResult, JsError> {
        #[cfg(feature = "wasm")]
        {
            return self.step_wasm(p, f, i, pc);
        }
        #[cfg(not(feature = "wasm"))]
        {
            return Err(JsError::validation(
                "WebAssembly is unavailable in this build".into(),
            ));
        }
    }

    /// A register move, a local slot access or a jump, run as its staged row on the running frame (`run_row`).
    /// The record is decoded once, and that operation is the row run. A jump on a heap value's truthiness is the
    /// VM's, which runs no guest code. A local slot the decode declines (`Operation::of` is `None`) is a Wasm step,
    /// as the general step always took it.
    // HAND-WRITTEN [Operation Jump; Operation JumpIf; Operation LoadLocalPlain; Operation Move; Operation StoreLocalPlain; dispatches per opcode or row]
    // Why: matches the Move, LoadLocalPlain, StoreLocalPlain, Jump and JumpIf operations to pick register rows by hand.
    // Delete by: a register-row query on the staged row (staged/register_frame.rs) should admit these rows, not an opcode match.
    pub(super) fn register_row_step(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let Some(
            operation @ (crate::staged::Operation::Move { .. }
            | crate::staged::Operation::LoadLocalPlain { .. }
            | crate::staged::Operation::StoreLocalPlain { .. }
            | crate::staged::Operation::Jump
            | crate::staged::Operation::JumpIf { .. }),
        ) = crate::staged::Operation::<u64, ()>::of(i)
        else {
            return self.step_wasm_or_unavailable(p, f, i, pc);
        };
        match self.run_row(p, f, i, pc, allow_inline_calls, operation) {
            RowRun::Done(_) => return Ok(StepResult::Continue),
            RowRun::Stop(stop) => return stop,
            RowRun::Declined => {}
        }
        let crate::staged::Operation::JumpIf { register, taken } = operation else {
            unreachable!("validated bytecode bounds the registers and slots of a register row");
        };
        if self.truthy(self.read(f, register)) == taken {
            *pc = i.jump_target() as usize;
        }
        Ok(StepResult::Continue)
    }

    /// `Runner::Flow`: a flow row that reads the program's constants (`LoadConst`) decodes over the active program's
    /// constants (`DecodeContext::constant_at`), then runs as its row on the frame, which answers every constant load.
    // HAND-WRITTEN [Operation LoadConst; dispatches per opcode or row]
    // Why: decodes the LoadConst row by hand with a constant lookup and runs it through the flow record path.
    // Delete by: the constant load row should be stepped by the staged step directly, with no per-opcode arm here.
    fn run_flow_record(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let constant_at = |index: usize| {
            self.active_constant(index)
                .map(crate::staged::Constant::untyped)
        };
        let context = crate::staged::DecodeContext {
            constant_at: Some(&constant_at),
            ..crate::staged::DecodeContext::EMPTY
        };
        match crate::staged::Operation::<u64, ()>::decode(i, context) {
            Some(operation @ crate::staged::Operation::LoadConst { .. }) => {
                match self.run_row(p, f, i, pc, allow_inline_calls, operation) {
                    RowRun::Done(_) => Ok(StepResult::Continue),
                    RowRun::Stop(stop) => stop,
                    RowRun::Declined => {
                        unreachable!("the interpreter frame answers every constant load")
                    }
                }
            }
            Some(_) => self.step_wasm_or_unavailable(p, f, i, pc),
            None => Err(JsError::validation(
                "constant index is outside program".into(),
            )),
        }
    }

    /// `Runner::RowThenGeneralBinary`: an arithmetic binary, its staged row first, then the record's general `Binary`
    /// on a miss. The Number relation of `==` or `===` leaves a pair that is no Number, and that relation names both
    /// operators, so the general `Binary` of the record (`CallOut::Binary`) answers it.
    fn run_row_then_general_binary(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        match self.step_row_of(
            p,
            f,
            i,
            pc,
            allow_inline_calls,
            crate::staged::DecodeContext::EMPTY,
        ) {
            RowRun::Done(_) => Ok(StepResult::Continue),
            RowRun::Stop(stop) => stop,
            RowRun::Declined => {
                let operation = crate::staged::Operation::<u64, ()>::Binary {
                    destination: i.result_register(),
                    left: i.operand_b(),
                    right: i.operand_c(),
                    operator: i.binary_operator(),
                };
                let completes = i.result_flags() & crate::bytecode::RETURN_REGISTER;
                match self.run_row_completed(p, f, i, pc, allow_inline_calls, operation, completes)
                {
                    RowRun::Done(_) => Ok(StepResult::Continue),
                    RowRun::Stop(stop) => stop,
                    RowRun::Declined => {
                        unreachable!("the interpreter frame answers the general binary row")
                    }
                }
            }
        }
    }
}
