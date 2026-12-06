//! Reflection of a function's caller and arguments, and the source text a function reports.

use super::*;

impl Vm {
    /// The source text `Function.prototype.toString` reports for `function`: one recorded for
    /// it (a dynamic function's synthesized source), otherwise its definition's range of the
    /// program source, made a string on first request and shared by every closure of it.
    pub fn function_source_value(&mut self, function: Value) -> Option<Value> {
        let source_atom = self.intern_atom("\0quench:function-source");
        if let Some(source) = self.own_property(function, source_atom) {
            return Some(source);
        }
        if let Some(FunctionRecord {
            kind: FunctionKind::Native(native),
            ..
        }) = self.core.heap.function(function)
            && *native != Native::FunctionBoundCall
            && let Some(name) = self.original_function_name(function)
        {
            let source = native_function_source(self.atom_name(name));
            return Some(self.core.heap.alloc_string(source.as_str().into()));
        }
        let Some(FunctionRecord {
            kind: FunctionKind::User(program, id),
            ..
        }) = self.core.heap.function(function)
        else {
            return None;
        };
        let (program, id) = (*program, *id);
        if let Some(source) = self.program_state.programs.function_source(program, id) {
            return Some(source);
        }
        let residual = self.program_state.programs.residual(program)?;
        let span = residual.functions.get(id as usize)?.header().source_span?;
        let text = residual.source.as_ref()?.slice(span.start, span.end)?;
        let source = self.core.heap.alloc_string(text.into());
        self.program_state
            .programs
            .cache_function_source(program, id, source)
            .or(Some(source))
    }

    pub(in crate::vm) fn function_caller_is_restricted(&self, function: Value) -> bool {
        match self.core.heap.function(function) {
            Some(FunctionRecord {
                kind: FunctionKind::User(program_id, id),
                ..
            }) => self
                .program_state
                .programs
                .get(*program_id)
                .is_some_and(|program| {
                    program
                        .function_get(*id as usize)
                        .is_some_and(|function| function.has_restricted_legacy_caller_access())
                }),
            Some(FunctionRecord {
                kind: FunctionKind::Native(_),
                ..
            }) => true,
            _ => false,
        }
    }

    /// `function_caller`, handed out: a caller whose `prototype` was deferred
    /// (`Function::prototype_unobservable`) gets it first, as its creation would have made
    /// it, so the value is the ordinary function it stands for.
    pub(in crate::vm) fn function_caller_value(
        &mut self,
        function: Value,
    ) -> Result<Value, JsError> {
        // Legacy reflection reads the frame stack (`Vm::materialize_deferred_lane`).
        self.materialize_deferred_lane();
        let mut caller = self.function_caller(function);
        if caller.as_known_closure().is_some() {
            caller = self.known_closure_function(caller)?;
        }
        let Some(record) = self.core.heap.function(caller) else {
            return Ok(caller);
        };
        let FunctionKind::User(program, id) = record.kind else {
            return Ok(caller);
        };
        let realm = self.record_realm(record);
        let deferred = self
            .program_state
            .programs
            .get(program)
            .is_some_and(|code| {
                code.functions.get(id as usize).is_some_and(|slot| {
                    slot.header().prototype_unobservable && !slot.header().is_arrow
                })
            });
        let atom = self.intern_atom("prototype");
        if deferred && self.own_property(caller, atom).is_none() {
            let parent = self.realm_object_prototype(realm);
            let prototype = self.core.heap.alloc_object(Self::empty_object(parent));
            self.define_instance_prototype(caller, atom, prototype, false, false)?;
        }
        Ok(caller)
    }

    /// The function object a call-only closure (`Value::known_closure`) stands for, made when
    /// legacy reflection hands it out: each frame running it names the object from then on,
    /// so further reads in those calls return the same one. A closure of another program than
    /// the running one is not handed out.
    pub(super) fn known_closure_function(&mut self, known: Value) -> Result<Value, JsError> {
        let Some((id, env)) = known.as_known_closure() else {
            return Ok(known);
        };
        let program = self.program_state.active_program;
        let Some(code) = self.program_state.programs.get(program) else {
            return Ok(Value::NULL);
        };
        if !self
            .frames
            .iter()
            .any(|frame| frame.context.callable() == Some(known) && frame.program == program)
        {
            return Ok(Value::NULL);
        }
        let function = self.closure(&code, id, env)?;
        for frame in self
            .frames
            .iter_mut()
            .filter(|frame| frame.context.callable() == Some(known))
        {
            frame.context = CallContext::Function(function);
        }
        Ok(function)
    }

    pub(super) fn function_caller(&self, function: Value) -> Value {
        let Some(mut index) = self
            .frames
            .iter()
            .rposition(|frame| frame.context.callable() == Some(function))
        else {
            return Value::NULL;
        };
        loop {
            if self.host_frame_hides_caller(index) {
                return Value::NULL;
            }
            let Some(parent) = index.checked_sub(1) else {
                return Value::NULL;
            };
            index = parent;
            match self.call_stack.frames[index].context {
                CallContext::DirectEval(_) => continue,
                CallContext::Internal | CallContext::IndirectEval(_) => return Value::NULL,
                CallContext::Function(caller) | CallContext::Constructor(caller) => {
                    // A call-only closure's function is a plain sloppy one of its frame's program
                    // (`Function::prototype_unobservable`).
                    if let Some((id, _)) = caller.as_known_closure() {
                        let visible = self
                            .program_state
                            .programs
                            .get(self.call_stack.frames[index].program)
                            .is_some_and(|program| {
                                program
                                    .function_get(id as usize)
                                    .is_some_and(|metadata| !metadata.strict)
                            });
                        return if visible { caller } else { Value::NULL };
                    }
                    return self.visible_user_caller(caller);
                }
            }
        }
    }

    /// The caller a `caller` read shows for a user function: the function itself when it is a
    /// plain sloppy function of the global realm, else null.
    pub(super) fn visible_user_caller(&self, caller: Value) -> Value {
        let Some(record) = self.core.heap.function(caller) else {
            return Value::NULL;
        };
        let FunctionKind::User(program_id, id) = &record.kind else {
            return Value::NULL;
        };
        let visible = self.record_realm(record) == self.core.realm.globals
            && self
                .program_state
                .programs
                .get(*program_id)
                .is_some_and(|program| {
                    program.function_get(*id as usize).is_some_and(|metadata| {
                        !metadata.strict && !metadata.is_async && !metadata.is_generator
                    })
                });
        if visible { caller } else { Value::NULL }
    }

    pub(in crate::vm) fn function_arguments(&mut self, function: Value) -> Result<Value, JsError> {
        self.materialize_deferred_lane();
        let Some(frame) = self
            .frames
            .iter()
            .rfind(|frame| frame.context.callable() == Some(function))
        else {
            return Ok(Value::NULL);
        };
        let program = self.program_state.programs.get(frame.program);
        let metadata = program
            .as_deref()
            .and_then(|program| program.function_get(frame.function as usize));
        let expose_callee = metadata.is_some_and(|metadata| metadata.simple_parameters);
        let reflected = (0..frame.reflected_parameters).map(|parameter| {
            let metadata = metadata.expect("reflected parameters belong to a live function");
            match metadata
                .local_registers
                .iter()
                .find(|entry| entry.local == parameter)
            {
                Some(entry) => frame.registers[usize::from(entry.register)],
                None => frame.locals[usize::from(parameter)],
            }
        });
        let values = reflected
            .chain(frame.original_arguments.iter().copied())
            .collect::<Vec<_>>();
        let arguments = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.realm_object_prototype(self.core.realm.globals)),
            crate::heap::ArrayElements::from_slice(&values),
        ));
        self.with_call_roots([arguments], |vm| {
            vm.initialize_arguments_object(arguments, Some(function), &values, expose_callee)?;
            Ok(arguments)
        })
    }
}
