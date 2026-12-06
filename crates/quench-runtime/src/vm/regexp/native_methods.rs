//! RegExp builtins: native methods.

use super::*;

impl Vm {
    pub(super) fn is_native_function(&self, value: Value, expected: Native) -> bool {
        matches!(
            self.core.heap.function(value),
            Some(FunctionRecord {
                kind: FunctionKind::Native(native),
                ..
            }) if *native == expected
        )
    }

    pub(in crate::vm) fn regexp_slot_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        match (native, self.core.heap.get(this)) {
            (Native::RegExpSource, Some(Cell::RegExp { meta, .. })) => Ok(self
                .core
                .heap
                .alloc_string(escape_regexp_source(&meta.source))),
            (Native::RegExpSource, _)
                if self
                    .realm
                    .intrinsics
                    .regexp_intrinsics
                    .get(&self.core.realm.globals)
                    .is_some_and(|intrinsics| intrinsics.prototype == this) =>
            {
                Ok(self.core.heap.alloc_string("(?:)".into()))
            }
            _ => Err(self.type_error(p, "RegExp accessor called on incompatible receiver".into())),
        }
    }

    pub(in crate::vm) fn regexp_flag_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let flags = match self.core.heap.get(this) {
            Some(Cell::RegExp { meta, .. }) => meta.flags,
            _ if self
                .realm
                .intrinsics
                .regexp_intrinsics
                .get(&self.core.realm.globals)
                .is_some_and(|intrinsics| intrinsics.prototype == this) =>
            {
                return Ok(Value::UNDEFINED);
            }
            _ => {
                return Err(
                    self.type_error(p, "RegExp accessor called on incompatible receiver".into())
                );
            }
        };
        let flag = REGEXP_FLAG_ACCESSORS
            .iter()
            .position(|(_, accessor, _)| *accessor == native)
            .map(RegExpFlags::at)
            .ok_or_else(|| JsError("invalid RegExp flag accessor".into()))?;
        Ok(if flags.contains(flag) {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_flags_native(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver], |vm| {
            if !vm.is_object_like(receiver) {
                return Err(vm.type_error(p, "RegExp.prototype.flags called on non-object".into()));
            }
            let mut flags = String::new();
            for (property, _, flag) in REGEXP_FLAG_ACCESSORS {
                let atom = vm.intern_atom(property);
                let value = vm.get_property(p, receiver, atom)?;
                if vm.truthy(value) {
                    flags.push(*flag);
                }
            }
            Ok(vm.core.heap.alloc_string(flags.into()))
        })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_to_string_native(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver], |vm| {
            if !vm.is_object_like(receiver) {
                return Err(vm.type_error(
                    p,
                    "RegExp.prototype.toString called on incompatible receiver".into(),
                ));
            }
            let source_atom = vm.intern_atom("source");
            let flags_atom = vm.intern_atom("flags");
            let source = vm.get_property(p, receiver, source_atom)?;
            let source = vm.coerce_js_string(p, source)?;
            let flags = vm.get_property(p, receiver, flags_atom)?;
            let flags = vm.coerce_js_string(p, flags)?;
            let mut output = Vec::new();
            output.push(REGEXP_DELIMITER);
            source.units().extend_into(&mut output);
            output.push(REGEXP_DELIMITER);
            flags.units().extend_into(&mut output);
            vm.string_from_units(&output)
        })
    }

    pub(in crate::vm) fn regexp_escape_native(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(input) = self.core.heap.string(value) else {
            return Err(self.type_error(program, "RegExp.escape requires a string value".into()));
        };
        Ok(self.core.heap.alloc_string(escape_regexp_string(input)))
    }
}
