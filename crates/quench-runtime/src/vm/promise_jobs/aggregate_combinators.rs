//! promise job queue: aggregate combinators.

use super::*;

/// Counts one element of `record`'s aggregate as settled, answering the collected values and
/// keys once the last element has settled.
pub(super) fn count_element_settled(
    record: &mut AggregateRecord,
) -> Option<(Vec<Value>, Option<Vec<Value>>)> {
    record.remaining = record.remaining.saturating_sub(1);
    (record.remaining == 0).then(|| (record.values.clone(), record.keys.clone()))
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn promise_aggregate(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
        mode: AggregateMode,
    ) -> Result<Value, JsError> {
        let constructor_root = self.core.heap.root(constructor);
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let source_root = self.core.heap.root(source);
        let mut capability = None;
        let mut promise_resolve_root = None;
        let outcome = (|| {
            capability = Some(self.new_aggregate_capability(p, constructor_root)?);
            let capability = capability.as_ref().unwrap();
            let Some(resolve) = self.aggregate_resolve_method(p, constructor_root, capability)?
            else {
                return Ok(self.core.heap.root_value(capability.output).unwrap());
            };
            promise_resolve_root = Some(self.core.heap.root(resolve));
            self.perform_promise_aggregate(
                p,
                constructor_root,
                source_root,
                capability,
                promise_resolve_root.unwrap(),
                mode,
            )
        })();
        self.unroot_aggregate(
            constructor_root,
            source_root,
            capability,
            promise_resolve_root,
        );
        outcome
    }

    /// A fresh promise capability of the constructor `constructor_root` roots, as the
    /// aggregate's output, resolve and reject.
    fn new_aggregate_capability(
        &mut self,
        p: &ResidualProgram,
        constructor_root: RootId,
    ) -> Result<AggregateCapabilityRoots, JsError> {
        let constructor = self.core.heap.root_value(constructor_root).unwrap();
        let (output, resolve, reject) = self.new_promise_capability(p, constructor)?;
        Ok(AggregateCapabilityRoots {
            output: self.core.heap.root(output),
            resolve: self.core.heap.root(resolve),
            reject: self.core.heap.root(reject),
        })
    }

    /// The `resolve` method of the constructor `constructor_root` roots. `None` means its
    /// lookup failed or was not callable, and the failure has rejected the output.
    fn aggregate_resolve_method(
        &mut self,
        p: &ResidualProgram,
        constructor_root: RootId,
        capability: &AggregateCapabilityRoots,
    ) -> Result<Option<Value>, JsError> {
        let resolve_atom = self.intern_atom("resolve");
        let constructor = self.core.heap.root_value(constructor_root).unwrap();
        match self.get_property(p, constructor, resolve_atom) {
            Ok(resolve) if self.is_function(resolve) => Ok(Some(resolve)),
            completion => {
                let error = match completion {
                    Err(error) => error,
                    Ok(_) => self.type_error(p, "Promise resolve method is not callable".into()),
                };
                let reject = self.core.heap.root_value(capability.reject).unwrap();
                self.reject_aggregate_completion(p, reject, error)?;
                Ok(None)
            }
        }
    }

    /// Releases the roots `promise_aggregate` took, once its run is over.
    fn unroot_aggregate(
        &mut self,
        constructor_root: RootId,
        source_root: RootId,
        capability: Option<AggregateCapabilityRoots>,
        promise_resolve_root: Option<RootId>,
    ) {
        self.core.heap.release_root(constructor_root);
        self.core.heap.release_root(source_root);
        if let Some(capability) = capability {
            for root in [capability.output, capability.resolve, capability.reject] {
                self.core.heap.release_root(root);
            }
        }
        if let Some(root) = promise_resolve_root {
            self.core.heap.release_root(root);
        }
    }

    pub(super) fn perform_promise_aggregate(
        &mut self,
        p: &ResidualProgram,
        constructor_root: RootId,
        source_root: RootId,
        capability: &AggregateCapabilityRoots,
        promise_resolve_root: RootId,
        mode: AggregateMode,
    ) -> Result<Value, JsError> {
        let mut input = match self.aggregate_input(p, source_root, mode) {
            Ok(input) => input,
            Err(error) => return self.reject_aggregate_output(p, capability, error),
        };
        self.insert_aggregate_record(capability, mode);
        let outcome = (|| {
            loop {
                let (key, value) = match self.aggregate_input_step(p, source_root, &mut input) {
                    Ok(Some(entry)) => entry,
                    Ok(None) => break,
                    Err(error) => return self.reject_aggregate_output(p, capability, error),
                };
                let enqueued = self.enqueue_aggregate_element(
                    p,
                    capability,
                    constructor_root,
                    promise_resolve_root,
                    key,
                    value,
                );
                if let Err(error) = enqueued {
                    return self.reject_aggregate_input_output(p, &input, capability, error);
                }
            }
            self.settle_aggregate_element(p, capability, mode)?;
            Ok(self.core.heap.root_value(capability.output).unwrap())
        })();
        self.release_aggregate_input(input);
        outcome
    }

    /// Registers the aggregate `capability` names, before any of its elements is read.
    fn insert_aggregate_record(
        &mut self,
        capability: &AggregateCapabilityRoots,
        mode: AggregateMode,
    ) {
        self.core.realm.promise.aggregates.insert(
            self.core.heap.root_value(capability.output).unwrap(),
            AggregateRecord {
                mode,
                output: self.core.heap.root_value(capability.output).unwrap(),
                resolve: self.core.heap.root_value(capability.resolve).unwrap(),
                reject: self.core.heap.root_value(capability.reject).unwrap(),
                remaining: AGGREGATE_ITERATION_SENTINEL,
                values: vec![],
                called: vec![],
                keys: mode.is_keyed().then(Vec::new),
            },
        );
    }

    /// Takes the next element of the aggregate `capability` names: its slot, then its
    /// resolution enqueued with the element's index.
    fn enqueue_aggregate_element(
        &mut self,
        p: &ResidualProgram,
        capability: &AggregateCapabilityRoots,
        constructor_root: RootId,
        promise_resolve_root: RootId,
        key: Option<Value>,
        value: Value,
    ) -> Result<(), JsError> {
        let index = self.push_aggregate_slot(capability, key);
        let (resolve, constructor) = (
            self.core.heap.root_value(promise_resolve_root).unwrap(),
            self.core.heap.root_value(constructor_root).unwrap(),
        );
        let resolved = self.aggregate_element_resolve(p, resolve, constructor, value)?;
        self.enqueue_aggregate_input(
            p,
            self.core.heap.root_value(capability.output).unwrap(),
            index,
            resolved,
        )
    }

    /// Appends a value slot (and a key slot, for a keyed aggregate) to the aggregate
    /// `capability` names, returning the slot's index.
    fn push_aggregate_slot(
        &mut self,
        capability: &AggregateCapabilityRoots,
        key: Option<Value>,
    ) -> usize {
        let record = self
            .realm
            .promise
            .aggregates
            .get_mut(&self.core.heap.root_value(capability.output).unwrap())
            .unwrap();
        let index = record.values.len();
        if let Some(key) = key {
            record.keys.as_mut().unwrap().push(key);
        }
        record.values.push(Value::UNDEFINED);
        record.called.push(false);
        record.remaining += 1;
        index
    }

    /// Counts one element of the aggregate `capability` names as settled. The last one
    /// settles the output with the collected results (`all`, `allSettled`) or with an
    /// `AggregateError` (`any`).
    fn settle_aggregate_element(
        &mut self,
        p: &ResidualProgram,
        capability: &AggregateCapabilityRoots,
        mode: AggregateMode,
    ) -> Result<(), JsError> {
        let record = self
            .realm
            .promise
            .aggregates
            .get_mut(&self.core.heap.root_value(capability.output).unwrap())
            .unwrap();
        let Some((values, keys)) = count_element_settled(record) else {
            return Ok(());
        };
        if mode.is_all() || mode.is_all_settled() {
            self.resolve_aggregate_results(p, capability, keys, values)
        } else if mode == AggregateMode::Any {
            let error = self.aggregate_error(p, values)?;
            self.call_value(
                p,
                self.core.heap.root_value(capability.reject).unwrap(),
                Value::UNDEFINED,
                &[error],
            )?;
            Ok(())
        } else {
            Ok(())
        }
    }

    /// Resolves the output of the aggregate `capability` names with its results; a throwing
    /// resolve rejects it instead.
    fn resolve_aggregate_results(
        &mut self,
        p: &ResidualProgram,
        capability: &AggregateCapabilityRoots,
        keys: Option<Vec<Value>>,
        values: Vec<Value>,
    ) -> Result<(), JsError> {
        let values = self.aggregate_result(keys, values)?;
        if let Err(error) = self.call_value(
            p,
            self.core.heap.root_value(capability.resolve).unwrap(),
            Value::UNDEFINED,
            &[values],
        ) {
            self.reject_aggregate_completion(
                p,
                self.core.heap.root_value(capability.reject).unwrap(),
                error,
            )?;
        }
        Ok(())
    }

    /// Rejects the output of `capability` with `error`, and answers the output.
    fn reject_aggregate_output(
        &mut self,
        p: &ResidualProgram,
        capability: &AggregateCapabilityRoots,
        error: JsError,
    ) -> Result<Value, JsError> {
        self.reject_aggregate_completion(
            p,
            self.core.heap.root_value(capability.reject).unwrap(),
            error,
        )?;
        Ok(self.core.heap.root_value(capability.output).unwrap())
    }

    /// Rejects the output of `capability` with `error`, closing the iteration of `input`
    /// first, and answers the output.
    fn reject_aggregate_input_output(
        &mut self,
        p: &ResidualProgram,
        input: &AggregateInput,
        capability: &AggregateCapabilityRoots,
        error: JsError,
    ) -> Result<Value, JsError> {
        self.reject_aggregate_input_completion(p, input, capability.reject, error)?;
        Ok(self.core.heap.root_value(capability.output).unwrap())
    }

    /// Releases the roots that hold the iteration of `input`.
    fn release_aggregate_input(&mut self, input: AggregateInput) {
        match input {
            AggregateInput::Iterable { iterator, next } => {
                self.core.heap.release_root(iterator);
                self.core.heap.release_root(next);
            }
            AggregateInput::Keyed { keys, .. } => {
                for key in keys {
                    self.core.heap.release_root(key);
                }
            }
        }
    }
}
