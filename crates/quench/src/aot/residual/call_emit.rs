//! The calls of known functions in a residual function: a direct call's arguments, as each parameter of the callee
//! holds them, and its value, as its return holds it.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::RegisterWindow;

impl Emitter<'_, '_> {
    /// A call of a known function with the registers of `window` and, for a constructor, its object.
    pub(super) fn call_function(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        this: Option<ir::Value>,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        self.note_call();
        let (index, signature) = self.declaration_of(function)?;
        let arguments = self.call_arguments(state, function, environment, this, window)?;
        let name = self
            .b
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                index,
            ));
        let signature = self.b.import_signature(signature);
        let callee_ref = self.b.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: true,
            patchable: false,
        });
        // A call whose callee raises nothing (`kinds::FunctionKinds::throws`) needs no handler record.
        let throws = self.callee(function)?.throws != Val::Unset;
        let handler = self.handler(self.at).filter(|_| throws);
        let result = match handler {
            Some(handler) => self.protected_call(callee_ref, &arguments, handler)?,
            None => code::call(self.b, callee_ref, &arguments),
        };
        self.reload_headers();
        self.call_held(function, &result)
    }

    /// `function`'s index among the module's functions and its signature.
    pub(super) fn declaration_of(&self, function: u32) -> Result<(u32, ir::Signature), String> {
        self.module
            .declared
            .get(function as usize)
            .cloned()
            .flatten()
            .ok_or_else(|| "a call of an undeclared function".to_owned())
    }

    /// The arguments of a call of `function`: its record where it is bound, its object where it takes one, then the
    /// registers of `window` as its parameters hold them.
    pub(super) fn call_arguments(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        this: Option<ir::Value>,
        window: RegisterWindow,
    ) -> Result<Vec<ir::Value>, String> {
        let callee = self.callee(function)?;
        if self.module.analysis.facts.bound(function) != environment.is_some() {
            return Err("a call of a bound closure without its record".into());
        }
        let mut arguments: Vec<ir::Value> = environment
            .into_iter()
            .chain(this.filter(|_| callee.this.is_pointer()))
            .collect();
        for (at, param) in callee.params.iter().enumerate() {
            if param.held_rank().is_none()
                && !param.is_pointer()
                && *param != Val::Boolean
                && !param.held_pair()
            {
                continue;
            }
            let held = match window.count > at as u16 {
                true => {
                    let kind = kinds::register(state, window.base + at as u16)?;
                    let held = self.read(usize::from(window.base) + at, &kind);
                    self.conform(held, &kind, param)?
                }
                false => Held::Known,
            };
            self.push_argument(&mut arguments, held, param)?;
        }
        Ok(arguments)
    }

    /// Appends the words `held` passes a parameter of kind `param` in.
    fn push_argument(&mut self, arguments: &mut Vec<ir::Value>, held: Held, param: &Val) -> Result<(), String> {
        match (held, param.held_rank()) {
            (Held::Number(value, from), Some(rank)) => arguments.push(self.widen(value, from, rank)),
            (Held::Pointer(value) | Held::Boolean(value), None) => arguments.push(value),
            (Held::Bytes(bytes, length), None) => arguments.extend([bytes, length]),
            // `undefined` (a missing argument) is the absent word of an int32-or-absent parameter (`optional_word`).
            (Held::Known, Some(kinds::RANK_OPTIONAL)) => arguments.push(code::constant(
                self.b,
                ir::types::I64,
                code::ABSENT_INT32,
            )),
            _ => return Err(format!("a parameter of {param:?} passed another kind")),
        }
        Ok(())
    }

    /// The value a call of `function` returned in the words `result`, as its return kind holds it.
    pub(super) fn call_held(&self, function: u32, result: &[ir::Value]) -> Result<Held, String> {
        let callee = self.callee(function)?;
        if let [bytes, length] = result[..] {
            return Ok(Held::Bytes(bytes, length));
        }
        let result = result.first().copied();
        Ok(match (callee.returns.held_rank(), result) {
            (Some(rank), Some(value)) => Held::Number(value, rank),
            (None, Some(value)) if callee.returns.is_pointer() => Held::Pointer(value),
            (None, Some(value)) if callee.returns == Val::Boolean => Held::Boolean(value),
            _ => Held::Known,
        })
    }
}

impl<'a> Emitter<'a, '_> {
    /// What the analysis knows of `function`, a reached one.
    pub(super) fn callee(&self, function: u32) -> Result<&'a kinds::FunctionKinds, String> {
        self.module
            .analysis
            .functions
            .get(function as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| "a call of an unreached function".to_owned())
    }
}
