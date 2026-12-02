//! iterator protocol: helper lifecycle.

use super::*;

impl Vm {
    pub(super) fn iterator_helper(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        kind: IteratorKind,
        helper: IteratorHelper,
    ) -> Result<Value, JsError> {
        let source = self.iterator_record(p, source)?;
        let prototypes = self
            .realm
            .intrinsics
            .iterator_prototypes
            .get(&self.realm.globals)
            .copied();
        let prototype = prototypes
            .map(|prototypes| prototypes.helper)
            .unwrap_or(self.iterator_helper_proto);
        let iterator = self.heap.alloc_iterator(IteratorRecord {
            object: Self::empty_object(prototype),
            source,
            kind,
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt {
                helper: Some(Box::new(helper)),
                ..Default::default()
            },
        });
        Ok(iterator)
    }

    pub(super) fn iterator_record(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Value, JsError> {
        match self.heap.iterator(iterator) {
            Some(IteratorRecord { ext, .. }) if ext.next_method.is_none() => {
                self.iterator_get_direct(p, iterator)
            }
            _ => Ok(iterator),
        }
    }

    pub(in crate::vm) fn iterator_helper_next(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (source, state, running, done) = match self.heap.iterator(iterator) {
            Some(IteratorRecord {
                source, done, ext, ..
            }) if let Some(helper) = &ext.helper => (
                *source,  // AUDIT(TOD-2542 #38) open work order (do it, then delete this comment; never delete it unfixed): read one enum {Plain, Helper(phase, helper), Done} and step the helper in place; this clone per step goes.
                helper.as_ref().clone(),
                ext.helper_phase == HelperPhase::Running,
                *done,
            ),
            _ => return Err(self.type_error(p, "iterator helper receiver is invalid".into())),
        };
        if done {
            return self.iterator_result(Value::UNDEFINED, true);
        }
        if running {
            return Err(self.type_error(p, "iterator helper is already executing".into()));
        }
        self.set_helper_phase(iterator, HelperPhase::Running);
        let result = self.iterator_helper_run(p, iterator, source, state, args);
        let result = match result {
            Ok(result) => Ok(result),
            Err(IteratorHelperFailure::Step(error)) => {
                self.mark_iterator_done(iterator);
                Err(error)
            }
            Err(IteratorHelperFailure::Abrupt(error)) => {
                self.mark_iterator_done(iterator);
                let _ = self.iterator_close(p, source);
                Err(error)
            }
        };
        self.set_helper_phase(iterator, HelperPhase::Idle);
        result
    }

    /// One step of a helper in state `state`, by the operator that made it (`iterator_helper_next`).
    fn iterator_helper_run(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        state: IteratorHelper,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        match state {
            IteratorHelper::Map { callback, index } => {
                self.iterator_helper_map(p, iterator, source, callback, index, args)
            }
            IteratorHelper::Filter { callback, index } => {
                self.iterator_helper_filter(p, iterator, source, callback, index, args)
            }
            IteratorHelper::Take { remaining } => {
                self.iterator_helper_take(p, iterator, source, remaining, args)
            }
            IteratorHelper::Drop { remaining } => {
                self.iterator_helper_drop(p, iterator, source, remaining, args)
            }
            IteratorHelper::FlatMap {
                callback,
                index,
                inner,
            } => self.iterator_helper_flat_map(p, iterator, source, callback, index, inner, args),
            other => self.iterator_helper_run_composite(p, iterator, other, args),
        }
    }

    /// `iterator_helper_run` for the Concat and Zip helpers. The RegExp string iterator is no
    /// helper, and the only other state here: it answers the error it always has.
    fn iterator_helper_run_composite(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        state: IteratorHelper,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        match state {
            IteratorHelper::Concat {
                items,
                methods,
                opened,
                next_item,
                active,
            } => self.iterator_helper_concat(
                p, iterator, items, methods, opened, next_item, active, args,
            ),
            IteratorHelper::Zip {
                iterators,
                padding,
                mode,
                keys,
                opened,
                done,
            } => self
                .iterator_helper_zip(p, iterator, iterators, padding, mode, keys, opened, done)
                .map_err(IteratorHelperFailure::Abrupt),
            _ => Err(self
                .type_error(p, "RegExp string iterator is not a helper".into())
                .into()),
        }
    }

    pub(super) fn set_helper_phase(&mut self, iterator: Value, phase: HelperPhase) {
        if let Some(IteratorRecord { ext, .. }) = self.heap.iterator_mut(iterator) {
            ext.helper_phase = phase;
        }
    }

    pub(in crate::vm) fn iterator_helper_return(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
    ) -> Result<Value, JsError> {
        let (done, running, started, active) = match self.heap.iterator(iterator) {
            Some(IteratorRecord {
                source, done, ext, ..
            }) if let Some(helper) = &ext.helper => {
                let active = helper_open_iterators(helper.as_ref(), *source);  // AUDIT(TOD-2542 #38) open work order (do it, then delete this comment; never delete it unfixed): match the single enum {Plain, Helper(phase, helper), Done} and write the phase once; the double write here goes.
                (
                    *done,
                    ext.helper_phase == HelperPhase::Running,
                    ext.helper_phase != HelperPhase::Fresh,
                    active,
                )
            }
            _ => return Err(self.type_error(p, "iterator helper receiver is invalid".into())),
        };
        if done {
            return self.iterator_result(Value::UNDEFINED, true);
        }
        if running {
            return Err(self.type_error(p, "iterator helper is already executing".into()));
        }
        self.set_helper_phase(iterator, HelperPhase::Running);
        let result = (|| {
            if !started {
                self.mark_iterator_done(iterator);
            }
            let close_result = self.iterator_close_all(p, &active, None);
            self.mark_iterator_done(iterator);
            close_result?;
            self.iterator_result(Value::UNDEFINED, true)
        })();
        self.set_helper_phase(iterator, HelperPhase::Idle);
        result
    }

    pub(super) fn iterator_helper_step(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        args: &[Value],
    ) -> Result<Option<Value>, JsError> {
        if let Some(IteratorRecord {
            source: iterator,
            kind: IteratorKind::Protocol,
            done: false,
            ext,
            ..
        }) = self.heap.iterator(source)
            && let Some(next) = ext.next_method
        {
            return self.iterator_step_with_method(p, *iterator, next, args);
        }
        let next_atom = self.runtime_atoms.next;
        self.with_call_roots([source], |vm| {
            let next = vm.get_property(p, source, next_atom)?;
            vm.with_call_roots([next], |vm| {
                vm.iterator_step_with_method(p, source, next, args)
            })
        })
    }

    pub(super) fn iterator_helper_step_for_helper(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        _args: &[Value],
    ) -> Result<Option<Value>, IteratorHelperFailure> {
        self.iterator_helper_step(p, source, &[])
            .map_err(IteratorHelperFailure::Step)
    }

    pub(super) fn iterator_step_with_method(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        next: Value,
        args: &[Value],
    ) -> Result<Option<Value>, JsError> {
        if !self.is_function(next) {
            return Err(self.type_error(p, "iterator next method is not callable".into()));
        }
        // The caller roots `source` and `next` for the call (`with_call_roots`).
        let result = self.call_value(p, next, source, args)?;
        self.with_call_roots([result], |vm| vm.iterator_result_value(p, result))
    }

    pub(super) fn mark_iterator_done(&mut self, iterator: Value) {
        if let Some(IteratorRecord { done, .. }) = self.heap.iterator_mut(iterator) {
            *done = true;
        }
    }

    pub(super) fn update_iterator_helper(&mut self, iterator: Value, state: IteratorHelper) {
        if let Some(IteratorRecord { ext, .. }) = self.heap.iterator_mut(iterator)
            && let Some(helper) = &mut ext.helper
        {
            **helper = state;
        }
    }
}

/// The iterators a helper's return closes: a Concat's or Zip's open inputs, otherwise the
/// helper's source, and a FlatMap's inner iterator with it.
fn helper_open_iterators(helper: &IteratorHelper, source: Value) -> Vec<Value> {
    match helper {
        IteratorHelper::Concat { active, .. } => active.iter().copied().collect(),
        IteratorHelper::Zip {
            iterators, opened, ..
        } => iterators
            .iter()
            .copied()
            .zip(opened.iter().copied())
            .filter_map(|(iterator, is_open)| is_open.then_some(iterator))
            .collect(),
        IteratorHelper::FlatMap {
            inner: Some(inner), ..
        } => vec![source, *inner],
        _ => vec![source],
    }
}
