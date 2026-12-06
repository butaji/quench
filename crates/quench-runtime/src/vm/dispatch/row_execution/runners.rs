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
                self.call_stack.frames[f]
                    .registers
                    .get(usize::from(i.a()))
                    .copied(),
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

    /// The runners `step_unlisted` leaves to this helper: the owner, literal, value and flow records, and the Wasm step.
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
            Runner::Owner => {
                self.owner_step(p, VarOwner::Frame(f), i, *pc)?;
                Ok(StepResult::Continue)
            }
            Runner::OwnedRow => self.run_owned_row(p, f, i, pc, allow_inline_calls),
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
