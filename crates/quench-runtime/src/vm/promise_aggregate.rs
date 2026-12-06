use super::promise::{AggregateJob, AggregateMode};
use super::property_key::PropertyKey;
use super::*;

impl Vm {
    pub(super) fn aggregate_result(
        &mut self,
        keys: Option<Vec<Value>>,
        values: Vec<Value>,
    ) -> Result<Value, JsError> {
        let Some(keys) = keys else {
            return Ok(self.core.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(self.prototypes.array_proto),
                values,
            )));
        };
        let result = self.core.heap.alloc_object(Self::empty_object(Value::NULL));
        for (key, value) in keys.into_iter().zip(values) {
            let key = if let Some(name) = self.core.heap.string(key).cloned() {
                PropertyKey::string(self.intern_js_atom(&name))
            } else if self.core.heap.is_symbol(key) {
                PropertyKey::symbol(key)
            } else {
                continue;
            };
            self.set_shape_property(result, key, value)?;
        }
        Ok(result)
    }

    #[quench_macros::test_visible]
    pub(super) fn aggregate_error(
        &mut self,
        p: &ResidualProgram,
        errors: Vec<Value>,
    ) -> Result<Value, JsError> {
        let array_prototype = self.array_prototype_for_realm(self.core.realm.globals);
        let errors = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(array_prototype),
            errors,
        ));
        let errors = self.core.heap.root(errors);
        let result = (|| {
            let message = self
                .core
                .heap
                .alloc_string("All promises were rejected".into());
            let error = self.construct_error_native(p, Native::AggregateError, &[message])?;
            self.with_call_roots([error], |vm| {
                let errors = vm.core.heap.root_value(errors).unwrap_or(Value::UNDEFINED);
                vm.set_builtin_value_named(error, "errors", errors)?;
                Ok(error)
            })
        })();
        self.core.heap.release_root(errors);
        result
    }

    /// `Call(promiseResolve, constructor, « value »)`: the intrinsic `Promise.resolve`, which
    /// the combinator read from its constructor once, is `PromiseResolve` itself, so it runs
    /// without a native call's dispatch.
    pub(super) fn aggregate_element_resolve(
        &mut self,
        p: &ResidualProgram,
        resolve: Value,
        constructor: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let intrinsic = self.core.heap.function(resolve).is_some_and(|function| {
            matches!(function.kind, FunctionKind::Native(Native::PromiseResolve))
                && function.env.is_null()
                && self.record_realm(function) == self.core.realm.globals
        });
        if intrinsic {
            return self.promise_resolve_for_constructor(p, constructor, value);
        }
        self.call_value(p, resolve, constructor, &[value])
    }

    /// `Invoke(input, "then", « fulfilled, rejected »)`. The intrinsic `then` of a promise whose
    /// species it reads without guest code only registers the reaction: its derived promise,
    /// which no code can reach and no host observes, settles nothing.
    fn aggregate_then(
        &mut self,
        p: &ResidualProgram,
        input: Value,
        then: Value,
        fulfilled: Value,
        rejected: Value,
    ) -> Result<(), JsError> {
        if self.is_intrinsic_promise_then(then)
            && self.is_promise(input)
            && !self.core.host.observes_promise_lifecycle()
            && self.promise_species_intrinsic(input)
        {
            self.perform_promise_then(p, input, fulfilled, rejected, Value::UNDEFINED);
            return Ok(());
        }
        self.call_value(p, then, input, &[fulfilled, rejected])
            .map(drop)
    }

    pub(super) fn enqueue_aggregate_input(
        &mut self,
        p: &ResidualProgram,
        aggregate: Value,
        index: usize,
        input: Value,
    ) -> Result<(), JsError> {
        let input_root = self.core.heap.root(input);
        let aggregate_root = self.core.heap.root(aggregate);
        let mut then_root = None;
        let outcome = (|| {
            let then_atom = self.atom_state.runtime_atoms.then;
            let then =
                self.get_property(p, self.core.heap.root_value(input_root).unwrap(), then_atom)?;
            if !self.is_function(then) {
                return Err(
                    self.type_error(p, "Promise resolve result has no callable then".into())
                );
            }
            then_root = Some(self.core.heap.root(then));
            let aggregate = self.core.heap.root_value(aggregate_root).unwrap();
            let (fulfilled, rejected) = self.aggregate_input_handlers(aggregate, index)?;
            let then = self.core.heap.root_value(then_root.unwrap()).unwrap();
            let input = self.core.heap.root_value(input_root).unwrap();
            self.aggregate_then(p, input, then, fulfilled, rejected)
        })();
        self.core.heap.release_root(input_root);
        self.core.heap.release_root(aggregate_root);
        if let Some(root) = then_root {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The fulfilled and rejected handlers that settle input `index` of `aggregate`, by the
    /// aggregate's mode.
    fn aggregate_input_handlers(
        &mut self,
        aggregate: Value,
        index: usize,
    ) -> Result<(Value, Value), JsError> {
        let (mode, resolve, reject) = self
            .realm
            .promise
            .aggregates
            .get(&aggregate)
            .map(|record| (record.mode, record.resolve, record.reject))
            .ok_or_else(|| JsError("invalid Promise aggregate".into()))?;
        Ok(match mode {
            AggregateMode::Race => (resolve, reject),
            AggregateMode::All | AggregateMode::AllKeyed => (
                self.aggregate_element_function(aggregate, index, false),
                reject,
            ),
            AggregateMode::Any => (
                resolve,
                self.aggregate_element_function(aggregate, index, true),
            ),
            AggregateMode::AllSettled | AggregateMode::AllSettledKeyed => (
                self.aggregate_element_function(aggregate, index, false),
                self.aggregate_element_function(aggregate, index, true),
            ),
        })
    }

    fn aggregate_element_function(
        &mut self,
        aggregate: Value,
        index: usize,
        rejected: bool,
    ) -> Value {
        let function = self.native_with_env(Native::PromiseAggregateJob, aggregate);
        self.core
            .realm
            .promise
            .aggregate_jobs
            .insert(function, AggregateJob { index, rejected });
        function
    }
}
