//! promise job queue: aggregate job runs.

use super::*;

impl Vm {
    pub(in crate::vm) fn promise_aggregate_job(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let job = self
            .active_native_callable()
            .ok_or_else(|| JsError("Promise aggregate job without callback".into()))?;
        let aggregate_job = self
            .realm
            .promise
            .aggregate_jobs
            .get(&job)
            .copied()
            .ok_or_else(|| JsError("stale Promise aggregate job".into()))?;
        let aggregate = self.heap.function(job).map_or(Value::UNDEFINED, |function| function.env);
        let Some((mode, resolve, reject)) = self
            .realm
            .promise
            .aggregates
            .get(&aggregate)
            .map(|record| (record.mode, record.resolve, record.reject))
        else {
            return Ok(Value::UNDEFINED);
        };
        match mode {
            AggregateMode::Race => {
                let settler = if aggregate_job.rejected {
                    reject
                } else {
                    resolve
                };
                self.call_value(p, settler, Value::UNDEFINED, &[value])?;
            }
            AggregateMode::All | AggregateMode::AllKeyed if aggregate_job.rejected => {
                self.call_value(p, reject, Value::UNDEFINED, &[value])?;
            }
            AggregateMode::Any if !aggregate_job.rejected => {
                self.call_value(p, resolve, Value::UNDEFINED, &[value])?;
            }
            AggregateMode::All
            | AggregateMode::AllKeyed
            | AggregateMode::AllSettled
            | AggregateMode::AllSettledKeyed
            | AggregateMode::Any => {
                let index = aggregate_job.index;
                let first_call = {
                    let record = self
                        .realm
                        .promise
                        .aggregates
                        .get_mut(&aggregate)
                        .unwrap();
                    match record.called.get_mut(index) {
                        Some(called) if !*called => {
                            *called = true;
                            true
                        }
                        _ => false,
                    }
                };
                if !first_call {
                    return Ok(Value::UNDEFINED);
                }
                let result = if mode.is_all_settled() {
                    let result = self
                        .heap
                        .alloc_object(Self::empty_object(self.object_proto));
                    let status_atom = self.intern_atom("status");
                    let status = if aggregate_job.rejected {
                        "rejected"
                    } else {
                        "fulfilled"
                    };
                    let status_value = self.heap.alloc_string(status.into());
                    self.set_property(result, status_atom, status_value)?;
                    let key_atom = self.intern_atom(if aggregate_job.rejected {
                        "reason"
                    } else {
                        "value"
                    });
                    self.set_property(result, key_atom, value)?;
                    result
                } else {
                    value
                };
                let completion = {
                    let record = self
                        .realm
                        .promise
                        .aggregates
                        .get_mut(&aggregate)
                        .unwrap();
                    record.values[index] = result;
                    record.remaining = record.remaining.saturating_sub(1);
                    (record.remaining == 0).then(|| (record.values.clone(), record.keys.clone()))
                };
                if let Some((values, keys)) = completion {
                    if mode == AggregateMode::Any {
                        let error = self.aggregate_error(p, values)?;
                        self.call_value(p, reject, Value::UNDEFINED, &[error])?;
                    } else {
                        let values = self.aggregate_result(keys, values)?;
                        self.call_value(p, resolve, Value::UNDEFINED, &[values])?;
                    }
                }
            }
        }
        Ok(Value::UNDEFINED)
    }
}
