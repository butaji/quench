//! Vm dispatch: row execution.

use super::*;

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
        use crate::staged::{Edge, Operation};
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
                self.frames[f].pc = *pc;
                self.frames[f].pc_is_resume = false;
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
                let function = self.frames[f].function;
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
        if self.pending_row.take().is_some() {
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
        if !matches!(run, RowRun::Done(_)) {
            return run;
        }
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
            self.frames[f].locals[local as usize] = value;
            if let Some(kept) = kept {
                self.write(f, local, kept);
            }
            self.profile.virtual_opcode(
                self.frames[f].program.raw(),
                crate::staged::STORE_LOCAL_PLAIN_ROW as usize,
            );
        }
        run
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
                let site = super::super::call_out::CallSite {
                    owner: VarOwner::Frame(f),
                    function: self.frames[f].function,
                    resume: *pc,
                };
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

    /// The runners `step_unlisted` leaves to this helper: the owner, literal, value and flow records, and the Wasm step.
    fn step_unlisted_rest(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
        runner: Runner,
    ) -> Result<StepResult, JsError> {
        match runner {
            // An environment local's or a by-name store's owner step, with no row first.
            Runner::Owner => {
                self.owner_step(p, VarOwner::Frame(f), i, *pc)?;
                Ok(StepResult::Continue)
            }
            Runner::OwnedRow => self.run_owned_row(p, f, i, pc, allow_inline_calls),
            Runner::Literal => self.run_literal_record(p, f, i, pc, allow_inline_calls),
            // A call-out row the interpreter's stage answers in place (`staged_value_step`). A record
            // that returns its result (`CallRest` ending an arrow's expression body) completes the
            // frame with it: the compiler emits no `Return` after it.
            Runner::Value => {
                let site = super::super::call_out::CallSite {
                    owner: VarOwner::Frame(f),
                    function: self.frames[f].function,
                    resume: *pc,
                };
                let (plain, returning) = i.split_return();
                self.staged_value_step(p, site, plain)?;
                if returning {
                    return Ok(StepResult::Return(self.read(f, plain.result_register())));
                }
                Ok(StepResult::Continue)
            }
            Runner::Flow => self.run_flow_record(p, f, i, pc, allow_inline_calls),
            #[cfg(feature = "wasm")]
            Runner::Wasm => self.step_wasm(p, f, i, pc),
            #[cfg(not(feature = "wasm"))]
            Runner::Wasm => Err(JsError::validation(
                "WebAssembly is unavailable in this build".into(),
            )),
            _ => unreachable!(
                "step_unlisted answers the runners it matches before this helper: {:?}",
                runner
            ),
        }
    }

    /// `Runner::RowOnly`: a record that decides its opcode alone, run as its staged row on the running frame.
    fn run_row_only(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        // A row that decides its opcode alone runs as its staged row on the frame, which never declines.
        // Decoded over the program's tables: a row-only record that names a site or constant (a template, a method
        // site) decodes only with them.
        match self.step_row_of(
            p,
            f,
            i,
            pc,
            allow_inline_calls,
            crate::staged::DecodeContext::of(p),
        ) {
            RowRun::Done(_) => Ok(StepResult::Continue),
            RowRun::Stop(stop) => stop,
            // A unary's row leaves where its words decide nothing the frame proves (an immediate no tag class
            // names, a Number row's miss); the VM's general unary (`Vm::unary`) answers every operand.
            RowRun::Declined if crate::staged::computes_unary(i.op()) => {
                self.run_declined_unary(p, f, i)
            }
            // A named read whose row leaves (a form its decode or plan does not take) is the VM's named read
            // (`load_field_step`), completed as the record asks: a `this` write, a return.
            RowRun::Declined if crate::staged::reads_named_field(i.op()) => {
                self.run_declined_named_read(p, f, i, *pc, allow_inline_calls)
            }
            RowRun::Declined => unreachable!(
                "a row-only opcode's staged row decides it: {:?} flags {:#x} register a {:?} at pc {}",
                i.op(),
                i.result_flags(),
                self.frames[f].registers.get(usize::from(i.a())).copied(),
                *pc
            ),
        }
    }

    /// A unary the staged row declined, run by the VM's general unary (`Vm::unary`).
    fn run_declined_unary(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> Result<StepResult, JsError> {
        let value = self.unary(p, i.unary_operator(), self.read(f, i.register_b()))?;
        self.write(f, i.result_register(), value);
        if i.result_flags() & crate::bytecode::RETURN_REGISTER != 0 {
            return Ok(StepResult::Return(value));
        }
        Ok(StepResult::Continue)
    }

    /// A named read the staged row declined, run by the VM's named read (`load_field_step`) at resume PC `pc`.
    fn run_declined_named_read(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let lookup = i.field_lookup().expect("a named read names its lookup");
        let value = match self.load_field_step(
            p,
            f,
            pc,
            lookup,
            Some(i.result_register()),
            allow_inline_calls && !i.writes_current_this(),
        )? {
            super::super::call_out::Loaded::Value(value) => value,
            super::super::call_out::Loaded::Pushed(step) => return Ok(step),
        };
        self.write(f, i.result_register(), value);
        if i.writes_current_this() {
            self.store_field_sink(p, f, i)?;
        }
        if i.result_flags() & crate::bytecode::RETURN_REGISTER != 0 {
            return Ok(StepResult::Return(value));
        }
        Ok(StepResult::Continue)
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

    /// `Runner::Call`: a call-family record, its staged row first, then the call's general form on the running frame
    /// (`call_forms`).
    fn run_call_record(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let form =
            crate::staged::invoke::general_call_form(i.op()).expect("a call runner names its form");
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
            RowRun::Declined => match InterpreterFrame::call_row(
                self as *mut Self,
                p,
                f,
                *pc,
                allow_inline_calls,
                i,
                form,
            ) {
                RowRun::Done(_) => Ok(StepResult::Continue),
                RowRun::Stop(stop) => stop,
                RowRun::Declined => unreachable!("the interpreter frame answers every call form"),
            },
        }
    }

    /// `Runner::OwnedRow`: an owner's step, its staged row first, then the owner's own step on a miss.
    fn run_owned_row(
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
            RowRun::Done(_) => return Ok(StepResult::Continue),
            RowRun::Declined => {}
            RowRun::Stop(stop) => return stop,
        }
        self.owner_step(p, VarOwner::Frame(f), i, *pc)?;
        Ok(StepResult::Continue)
    }

    /// `Runner::Literal`: a literal's allocation or element definition, its staged row (`decode_literal`), run
    /// completed. Its return flags complete the frame as the record asks. A superinstruction's pair reads its four
    /// parts from the program's table.
    fn run_literal_record(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let parts = crate::staged::super_const_array_family(i.op())
            .then(|| p.superinstructions[i.superinstruction_index()].wide);
        let (operation, completes) =
            crate::staged::Operation::<u64, ()>::decode_literal_completed_with(i, parts, ())
                .expect("a literal row decodes");
        match self.run_row_completed(p, f, i, pc, allow_inline_calls, operation, completes) {
            RowRun::Done(_) => Ok(StepResult::Continue),
            RowRun::Stop(stop) => stop,
            RowRun::Declined => unreachable!(
                "the interpreter frame answers every literal row: {:?}",
                i.op()
            ),
        }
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
            #[cfg(feature = "wasm")]
            Some(_) => self.step_wasm(p, f, i, pc),
            #[cfg(not(feature = "wasm"))]
            Some(_) => Err(JsError::validation(
                "WebAssembly is unavailable in this build".into(),
            )),
            None => Err(JsError::validation(
                "constant index is outside program".into(),
            )),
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
}
