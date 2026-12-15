//! Vm dispatch: the record runners of row execution that no staged row names by opcode.

use super::*;

impl Vm {
    /// `Runner::RowOnly`: a record that decides its opcode alone, run as its staged row on the running frame.
    pub(super) fn run_row_only(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        // A row that decides its opcode alone runs as its staged row on the frame, which never declines.
        // Decoded over the program's tables: a row-only record naming a site or constant decodes only with them.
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
            RowRun::Declined => self.run_declined_row(p, f, i, pc, allow_inline_calls),
        }
    }

    /// A row-only record whose staged row declined, by the VM's general operation for its opcode.
    fn run_declined_row(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        if matches!(
            i.op(),
            crate::bytecode::Op::CountedLoopPrep | crate::bytecode::Op::CountedLoopStep
        ) {
            self.run_declined_counted_loop(p, f, i, pc)?;
            return Ok(StepResult::Continue);
        }
        // A unary's row leaves where its words decide nothing the frame proves (an immediate no tag class
        // names, a Number row's miss); the VM's general unary (`Vm::unary`) answers every operand.
        if crate::staged::computes_unary(i.op()) {
            return self.run_declined_unary(p, f, i);
        }
        // A named read whose row leaves (a form its decode or plan does not take) is the VM's named read
        // (`load_field_step`), completed as the record asks: a `this` write, a return.
        if crate::staged::reads_named_field(i.op()) {
            return self.run_declined_named_read(p, f, i, *pc, allow_inline_calls);
        }
        // A `Return` of no values, which the staged decoder refuses, settles its count as the
        // general loop's return arm does.
        assert!(
            i.returns_no_values(),
            "a row-only opcode's staged row decides it: {:?} flags {:#x} register a {:?} at pc {}",
            i.op(),
            i.result_flags(),
            self.frames[f].registers.get(usize::from(i.a())).copied(),
            pc
        );
        self.settle_return_count(i.returns_no_values());
        Ok(StepResult::Return(self.read(f, i.register_a())))
    }

    /// A counted-loop row the staged frame declined, run by the VM's general path (`vm::counted_loop`). Its edge is the
    /// skip of `CountedLoopPrep` and the head of `CountedLoopStep`, both the instruction's target.
    fn run_declined_counted_loop(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
    ) -> Result<(), JsError> {
        let jump = match i.op() {
            crate::bytecode::Op::CountedLoopPrep => {
                self.counted_loop_prepare(p, f, crate::bytecode::Register::from_raw(i.a()))?
            }
            _ => self.counted_loop_advance(
                f,
                crate::bytecode::Register::from_raw(i.a()),
                crate::bytecode::Register::from_raw(i.b()),
            ),
        };
        if jump {
            *pc = i.jump_target() as usize;
            self.frames[f].pc = *pc;
            self.frames[f].pc_is_resume = false;
            self.maybe_collect(p);
        }
        Ok(())
    }

    /// A unary the staged row declined, run by the VM's general unary (`Vm::unary`).
    fn run_declined_unary(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> Result<StepResult, JsError> {
        let operator = i.unary_operator();
        let operand = self.read(f, i.register_b());
        let value = if operator == crate::vm::operations::unary_operator::LogicalNot {
            let truth = crate::staged::TruthRule::from_flag(u16::from(
                i.boolean_field(crate::bytecode::InstructionField::C)
                    .unwrap_or(false),
            ));
            self.logical_not_under(operand, truth)
        } else {
            self.unary(p, operator, operand)?
        };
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
            crate::vm::call_out::Loaded::Value(value) => value,
            crate::vm::call_out::Loaded::Pushed(step) => return Ok(step),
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

    /// `Runner::Call`: a call-family record, its staged row first, then the call's general form on the running frame
    /// (`call_forms`).
    pub(super) fn run_call_record(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let form =
            crate::staged::invoke::general_call_form(i.op()).expect("a call runner names its form");
        if let Some(step) = self
            .step_row_of(
                p,
                f,
                i,
                pc,
                allow_inline_calls,
                crate::staged::DecodeContext::EMPTY,
            )
            .completed()
        {
            return step;
        }
        InterpreterFrame::call_row(self as *mut Self, p, f, *pc, allow_inline_calls, i, form)
            .completed()
            .unwrap_or_else(|| unreachable!("the interpreter frame answers every call form"))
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
            crate::staged::Operation::<u64, ()>::decode_literal_completed_with(i, parts, || ())
                .expect("a literal row decodes");
        match self.run_row_completed(p, f, i, pc, allow_inline_calls, operation, completes.raw()) {
            RowRun::Done(_) => Ok(StepResult::Continue),
            RowRun::Stop(stop) => stop,
            RowRun::Declined => unreachable!(
                "the interpreter frame answers every literal row: {:?}",
                i.op()
            ),
        }
    }

    /// `Runner::Value`: a call-out row the interpreter's stage answers in place (`staged_value_step`). A record
    /// that returns its result (`CallRest` ending an arrow's expression body) completes the frame with it: the
    /// compiler emits no `Return` after it.
    fn run_value_record(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: &mut usize,
    ) -> Result<StepResult, JsError> {
        let site = self.frame_call_site(f, *pc);
        let (plain, returning) = i.split_return();
        self.staged_value_step(p, site, plain)?;
        if returning {
            return Ok(StepResult::Return(self.read(f, plain.result_register())));
        }
        Ok(StepResult::Continue)
    }

    /// The runners `step_unlisted` leaves to this helper: the literal, value and flow records, and the Wasm step.
    pub(super) fn step_unlisted_rest(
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
            Runner::Literal => self.run_literal_record(p, f, i, pc, allow_inline_calls),
            Runner::Value => self.run_value_record(p, f, i, pc),
            Runner::Flow => self.run_flow_record(p, f, i, pc, allow_inline_calls),
            Runner::Wasm => self.step_wasm_or_unavailable(p, f, i, pc),
            _ => unreachable!(
                "step_unlisted answers the runners it matches before this helper: {:?}",
                runner
            ),
        }
    }
}
