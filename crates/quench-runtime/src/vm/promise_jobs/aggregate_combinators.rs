//! promise job queue: aggregate combinators.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn promise_aggregate(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
        mode: AggregateMode,
    ) -> Result<Value, JsError> {
        let constructor_root = self.heap.root(constructor);
        let source_root = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let mut capability = None;
        let mut promise_resolve_root = None;
        let outcome = (|| {
            let constructor = self.heap.root_value(constructor_root).unwrap();
            let (output, resolve, reject) = self.new_promise_capability(p, constructor)?;
            capability = Some(AggregateCapabilityRoots {
                output: self.heap.root(output),
                resolve: self.heap.root(resolve),
                reject: self.heap.root(reject),
            });
            let capability = capability.as_ref().unwrap();
            let resolve_atom = self.intern_atom("resolve");
            let constructor = self.heap.root_value(constructor_root).unwrap();
            let resolve = match self.get_property(p, constructor, resolve_atom) {
                Ok(resolve) if self.is_function(resolve) => resolve,
                completion => {
                    let error = match completion {
                        Err(error) => error,
                        Ok(_) => {
                            self.type_error(p, "Promise resolve method is not callable".into())
                        }
                    };
                    let reject = self.heap.root_value(capability.reject).unwrap();
                    self.reject_aggregate_completion(p, reject, error)?;
                    return Ok(self.heap.root_value(capability.output).unwrap());
                }
            };
            promise_resolve_root = Some(self.heap.root(resolve));
            self.perform_promise_aggregate(
                p,
                constructor_root,
                source_root,
                capability,
                promise_resolve_root.unwrap(),
                mode,
            )
        })();
        self.heap.release_root(constructor_root);
        self.heap.release_root(source_root);
        if let Some(capability) = capability {
            for root in [capability.output, capability.resolve, capability.reject] {
                self.heap.release_root(root);
            }
        }
        if let Some(root) = promise_resolve_root {
            self.heap.release_root(root);
        }
        outcome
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
            Err(error) => {
                self.reject_aggregate_completion(
                    p,
                    self.heap.root_value(capability.reject).unwrap(),
                    error,
                )?;
                return Ok(self.heap.root_value(capability.output).unwrap());
            }
        };
        self.realm.promise.aggregates.insert(
            self.heap.root_value(capability.output).unwrap(),
            AggregateRecord {
                mode,
                output: self.heap.root_value(capability.output).unwrap(),
                resolve: self.heap.root_value(capability.resolve).unwrap(),
                reject: self.heap.root_value(capability.reject).unwrap(),
                remaining: AGGREGATE_ITERATION_SENTINEL,
                values: vec![],
                called: vec![],
                keys: mode.is_keyed().then(Vec::new),
            },
        );
        let outcome = (|| {
            loop {
                let (key, value) = match self.aggregate_input_step(p, source_root, &mut input) {
                    Ok(Some(entry)) => entry,
                    Ok(None) => break,
                    Err(error) => {
                        self.reject_aggregate_completion(
                            p,
                            self.heap.root_value(capability.reject).unwrap(),
                            error,
                        )?;
                        return Ok(self.heap.root_value(capability.output).unwrap());
                    }
                };
                let index = {
                    let record = self
                        .realm
                        .promise
                        .aggregates
                        .get_mut(&self.heap.root_value(capability.output).unwrap())
                        .unwrap();
                    let index = record.values.len();
                    if let Some(key) = key {
                        record.keys.as_mut().unwrap().push(key);
                    }
                    record.values.push(Value::UNDEFINED);
                    record.called.push(false);
                    record.remaining += 1;
                    index
                };
                let (resolve, constructor) = (
                    self.heap.root_value(promise_resolve_root).unwrap(),
                    self.heap.root_value(constructor_root).unwrap(),
                );
                let resolved = match self.aggregate_element_resolve(p, resolve, constructor, value)
                {
                    Ok(value) => value,
                    Err(error) => {
                        self.reject_aggregate_input_completion(
                            p,
                            &input,
                            capability.reject,
                            error,
                        )?;
                        return Ok(self.heap.root_value(capability.output).unwrap());
                    }
                };
                if let Err(error) = self.enqueue_aggregate_input(
                    p,
                    self.heap.root_value(capability.output).unwrap(),
                    index,
                    resolved,
                ) {
                    self.reject_aggregate_input_completion(p, &input, capability.reject, error)?;
                    return Ok(self.heap.root_value(capability.output).unwrap());
                }
            }
            let completion = {
                let record = self
                    .realm
                    .promise
                    .aggregates
                    .get_mut(&self.heap.root_value(capability.output).unwrap())
                    .unwrap();
                record.remaining = record.remaining.saturating_sub(1);
                (record.remaining == 0).then(|| (record.values.clone(), record.keys.clone()))
            };
            if let Some((values, keys)) = completion {
                if mode.is_all() || mode.is_all_settled() {
                    let values = self.aggregate_result(keys, values)?;
                    if let Err(error) = self.call_value(
                        p,
                        self.heap.root_value(capability.resolve).unwrap(),
                        Value::UNDEFINED,
                        &[values],
                    ) {
                        self.reject_aggregate_completion(
                            p,
                            self.heap.root_value(capability.reject).unwrap(),
                            error,
                        )?;
                    }
                } else if mode == AggregateMode::Any {
                    let error = self.aggregate_error(p, values)?;
                    self.call_value(
                        p,
                        self.heap.root_value(capability.reject).unwrap(),
                        Value::UNDEFINED,
                        &[error],
                    )?;
                }
            }
            Ok(self.heap.root_value(capability.output).unwrap())
        })();
        match input {
            AggregateInput::Iterable { iterator, next } => {
                self.heap.release_root(iterator);
                self.heap.release_root(next);
            }
            AggregateInput::Keyed { keys, .. } => {
                for key in keys {
                    self.heap.release_root(key);
                }
            }
        }
        outcome
    }
}
