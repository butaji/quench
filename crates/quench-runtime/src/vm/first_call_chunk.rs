//! Functions whose load deferred their compilation (`CallFirstChunk`): the load
//! compiled a stub in their place, and the first call compiles the function's source as a
//! program of its own, a chunk, whose function then stands for it. The stub's function entry
//! keeps that function as its compiled code (`FunctionSlot::compiled_code`), which every
//! closure of the stub enters.
use super::*;

/// The code a stub's first call compiled: the program and function a call enters.
pub(super) type CompiledCode = (ProgramId, u32);

impl Vm {
    /// `i`, at `pc`, the stub body of frame `f`'s callee (`CallFirstChunk`): compiles the stub's
    /// chunk where it has no code yet, then calls or constructs the callee, which enters the
    /// chunk's code, with the arguments array of register B.
    #[cfg_attr(not(stencil_build), inline(never))]
    pub(super) fn call_first_chunk(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Result<(), JsError> {
        let frame = &mut *self.frames[f];
        (frame.pc, frame.pc_is_resume) = (pc, true);
        let (context, this, stub) = (frame.context, frame.this, (frame.program, frame.function));
        let callee = context
            .callable()
            .ok_or_else(|| JsError::validation("a first-call stub runs without a callee".into()))?;
        let args = self.array_values(self.stub_arguments(f, i))?;
        if p.entered_code(stub.1).is_none() {
            self.compile_first_chunk(p, stub)?;
        }
        let value = self.invoke_first_chunk_callee(p, (f, i), context, callee, this, &args)?;
        self.write(f, i.result_register(), value);
        Ok(())
    }

    /// Calls or constructs the stub's `callee` with `args`, as the stub's call context says.
    fn invoke_first_chunk_callee(
        &mut self,
        p: &ResidualProgram,
        (f, i): (usize, WideInstruction),
        context: CallOrigin,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if context.is_constructor() {
            // A `super()` call constructs the stub with its derived class as `new.target`.
            let new_target = Some(self.read(f, i.register_c()))
                .filter(|value| !value.is_undefined())
                .unwrap_or(callee);
            self.construct_value_with_new_target(p, callee, new_target, args)
        } else {
            self.call_value(p, callee, this, args)
        }
    }

    /// The arguments array of frame `f`'s stub body, whose `CallFirstChunk` is `i`: its rest
    /// parameter's local, slot 0 as the stub's only parameter, which binding made from the values
    /// passed. Register B, which the body loaded from it, is read only where the slot does not
    /// hold the array (a parameter promoted to a register clears its slot): a lane that ran the
    /// load in a frameless activation and left at this instruction, which no row stages, hands
    /// the general loop the frame's own register file without the load's write (babel-wtb with
    /// stubbed arrows read a stale value there).
    fn stub_arguments(&self, f: usize, i: WideInstruction) -> Value {
        self.frames[f]
            .locals
            .first()
            .copied()
            .filter(|value| self.heap.array_elements(*value).is_some())
            .unwrap_or_else(|| self.read(f, i.register_b()))
    }

    /// The code of stub `function` of `p` (`stub.0`): the function's source alone, compiled as a
    /// Script at its place in `p`'s text, the first time it is called. The code is kept by the
    /// stub's function entry, so every later call, of any closure of the stub, enters it.
    pub fn compile_first_chunk(
        &mut self,
        p: &ResidualProgram,
        (program, function): (ProgramId, u32),
    ) -> Result<CompiledCode, JsError> {
        if let Some(code) = p.entered_code(function) {
            return Ok(code);
        }
        let code = self.compile_first_chunk_anew(p, (program, function))?;
        p.functions[function as usize].set_compiled_code(code);
        Ok(code)
    }

    #[cfg(not(feature = "lane"))]
    fn compile_first_chunk_anew(
        &mut self,
        _p: &ResidualProgram,
        _target: (ProgramId, u32),
    ) -> Result<CompiledCode, JsError> {
        Err(JsError::validation(
            "dynamic source compilation requires the interpreter".into(),
        ))
    }

    #[cfg(feature = "lane")]
    fn compile_first_chunk_anew(
        &mut self,
        p: &ResidualProgram,
        (program, function): (ProgramId, u32),
    ) -> Result<CompiledCode, JsError> {
        if let Some(appended) = self.append_first_chunk(p, (program, function)) {
            return Ok(appended);
        }
        let span = p.functions[function as usize]
            .header()
            .source_span
            .ok_or_else(|| JsError::validation("a first-call stub keeps no source".into()))?;
        let residual = self.compiled_chunk_residual(p, function, span)?;
        let target = first_chunk_function(&residual, span)?;
        self.store_first_chunk(p, residual, (program, target))
    }

    /// The residual program of the chunk of stub `function`, whose source is `span`.
    #[cfg(feature = "lane")]
    fn compiled_chunk_residual(
        &mut self,
        p: &ResidualProgram,
        function: u32,
        span: crate::bytecode::SourceSpan,
    ) -> Result<ResidualProgram, JsError> {
        // A body too deep for the stack reports it here, where it compiles, as V8 does.
        match crate::Engine::specialize_first_call_chunk(p, function, span, &*self) {
            Ok(residual) => Ok(residual),
            Err(errors)
                if errors
                    .iter()
                    .any(crate::compile::Diagnostic::is_stack_exhausted) =>
            {
                Err(self.stack_exhaustion_error())
            }
            Err(_) => Err(JsError::validation(
                "a first-call chunk does not compile".into(),
            )),
        }
    }

    /// Stores the chunk `residual` of stub program `program` as the program of the chunk's
    /// function `target`, which inherits the stub's scope and origin.
    #[cfg(feature = "lane")]
    fn store_first_chunk(
        &mut self,
        p: &ResidualProgram,
        residual: ResidualProgram,
        (program, target): (ProgramId, usize),
    ) -> Result<CompiledCode, JsError> {
        let chunk = self
            .store_dynamic_program(residual)
            .ok_or_else(|| self.expected_error(p, Expected::DynamicProgramStoreIsFull))?;
        self.programs.inherit_scope(chunk, program);
        if let Some(caller) = self.programs.eval_origin(program) {
            self.programs.set_origin(
                chunk,
                program_store::CompilationOrigin::Eval {
                    caller: Some(caller),
                },
            );
        }
        if let Some(name) = self.programs.script_or_module(program) {
            self.programs.set_script_or_module(chunk, name);
        }
        Ok((chunk, target as u32))
    }
}

/// The index of the function of `residual` that stands for the stub's source at `span`: the
/// root's child that starts there.
#[cfg(feature = "lane")]
fn first_chunk_function(
    residual: &ResidualProgram,
    span: crate::bytecode::SourceSpan,
) -> Result<usize, JsError> {
    residual
        .functions
        .iter()
        .position(|slot| {
            slot.header().parent == Some(0)
                && slot
                    .header()
                    .source_span
                    .is_some_and(|own| own.start == span.start)
        })
        .ok_or_else(|| JsError::validation("a first-call chunk holds no function".into()))
}

#[cfg(test)]
#[path = "first_call_chunk_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "first_call_direct_tests.rs"]
mod direct_tests;
