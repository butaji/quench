//! primitive method dispatch: call target resolution.

use super::*;

impl Vm {
    /// The code a call of function `id` of `program` enters: the code its first call compiled,
    /// once a first-call stub did, for every closure of the stub alike.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn entered_code(&self, program: ProgramId, id: u32) -> (ProgramId, u32) {
        self.programs
            .residual(program)
            .and_then(|code| code.entered_code(id))
            .unwrap_or((program, id))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn call_target(&self, callee: Value) -> Result<CallTarget, JsError> {
        match self.heap.function(callee) {
            Some(record) => match record.kind() {
                FunctionKind::User(program, id) => {
                    let (program, id) = self.entered_code(program, id);
                    Ok(CallTarget::User(program, id, record.env))
                }
                FunctionKind::Native(native) => Ok(CallTarget::Native(native)),
            },
            // A call-only closure enters its function of the running program, whose code alone
            // names its binding (`Value::known_closure`).
            None => match callee.as_known_closure() {
                Some((id, env)) => {
                    let (program, id) = self.entered_code(self.active.program, id);
                    Ok(CallTarget::User(program, id, env))
                }
                None => self.non_callable_target(callee, self.heap.get(callee)),
            },
        }
    }

    /// The user function `callee` names when it belongs to the current realm: the one
    /// target an in-loop frame push can enter without switching realm or program state.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn same_realm_user_target(
        &self,
        callee: Value,
    ) -> Option<(super::super::ProgramId, u32, Value)> {
        match self.heap.function(callee) {
            Some(record) if self.record_realm(record) == self.realm.globals => match record.kind() {
                FunctionKind::User(program, id) => {
                    let (program, id) = self.entered_code(program, id);
                    Some((program, id, record.env))
                }
                FunctionKind::Native(_) => None,
            },
            Some(_) => None,
            // A call-only closure of the running program (`Value::known_closure`).
            None => callee.as_known_closure().map(|(id, env)| {
                let (program, id) = self.entered_code(self.active.program, id);
                (program, id, env)
            }),
        }
    }

    /// `same_realm_user_target`, and whether its body is numeric (`DispatchClass::Numeric`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn same_realm_script_target(
        &self,
        callee: Value,
    ) -> Option<(super::super::ProgramId, u32, Value, bool)> {
        self.same_realm_user_target(callee)
            .map(|(program, id, env)| (program, id, env, self.numeric_body(program, id)))
    }

    pub(in crate::vm) fn non_callable_target(
        &self,
        _callee: Value,
        _cell: Option<&Cell>,
    ) -> Result<CallTarget, JsError> {
        Err(JsError(
            super::super::call_printer::NOT_CALLABLE_MESSAGE.into(),
        ))
    }
}
