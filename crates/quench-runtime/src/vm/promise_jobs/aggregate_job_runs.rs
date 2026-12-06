//! promise job queue: aggregate job runs.

use super::super::promise::AggregateJob;
use super::aggregate_combinators::count_element_settled;
use super::*;

impl Vm {
    pub(in crate::vm) fn promise_aggregate_job(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let (aggregate_job, aggregate) = self.active_aggregate_job()?;
        let Some((mode, resolve, reject)) = self.aggregate_settlers(aggregate) else {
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
                self.settle_element(p, aggregate, aggregate_job, mode, (resolve, reject), value)?;
            }
        }
        Ok(Value::UNDEFINED)
    }

    /// The mode and settlers of `aggregate`, or `None` when it has no record.
    fn aggregate_settlers(&self, aggregate: Value) -> Option<(AggregateMode, Value, Value)> {
        self.core
            .realm
            .promise
            .aggregates
            .get(&aggregate)
            .map(|record| (record.mode, record.resolve, record.reject))
    }

    /// The aggregate job the active native function runs, with the aggregate it belongs to.
    fn active_aggregate_job(&mut self) -> Result<(AggregateJob, Value), JsError> {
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
        let aggregate = self
            .heap
            .function(job)
            .map_or(Value::UNDEFINED, |function| function.env);
        Ok((aggregate_job, aggregate))
    }

    /// Settles element `aggregate_job` of `aggregate` with `value` the first time it is
    /// called; the aggregate's last settled element settles the aggregate itself, with an
    /// `AggregateError` for `any` and the results otherwise.
    fn settle_element(
        &mut self,
        p: &ResidualProgram,
        aggregate: Value,
        aggregate_job: AggregateJob,
        mode: AggregateMode,
        (resolve, reject): (Value, Value),
        value: Value,
    ) -> Result<(), JsError> {
        let index = aggregate_job.index;
        if !self.claim_aggregate_element(aggregate, index) {
            return Ok(());
        }
        let result = self.settled_element_value(mode, aggregate_job.rejected, value)?;
        let record = self
            .core
            .realm
            .promise
            .aggregates
            .get_mut(&aggregate)
            .unwrap();
        record.values[index] = result;
        let Some((values, keys)) = count_element_settled(record) else {
            return Ok(());
        };
        if mode == AggregateMode::Any {
            let error = self.aggregate_error(p, values)?;
            self.call_value(p, reject, Value::UNDEFINED, &[error])?;
        } else {
            let values = self.aggregate_result(keys, values)?;
            self.call_value(p, resolve, Value::UNDEFINED, &[values])?;
        }
        Ok(())
    }

    /// Marks element `index` of `aggregate` called, answering whether this is its first call.
    fn claim_aggregate_element(&mut self, aggregate: Value, index: usize) -> bool {
        let record = self
            .core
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
    }

    /// The value an element settles its aggregate with: `allSettled` wraps it in a
    /// `{ status, value }` or `{ status, reason }` record.
    fn settled_element_value(
        &mut self,
        mode: AggregateMode,
        rejected: bool,
        value: Value,
    ) -> Result<Value, JsError> {
        if !mode.is_all_settled() {
            return Ok(value);
        }
        let result = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.object_proto));
        let status_atom = self.intern_atom("status");
        let status = if rejected { "rejected" } else { "fulfilled" };
        let status_value = self.core.heap.alloc_string(status.into());
        self.set_property(result, status_atom, status_value)?;
        let key_atom = self.intern_atom(if rejected { "reason" } else { "value" });
        self.set_property(result, key_atom, value)?;
        Ok(result)
    }
}
