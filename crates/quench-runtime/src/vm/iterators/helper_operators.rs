//! iterator protocol: helper operators.

use super::*;

impl Vm {
    pub(super) fn iterator_helper_map(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        callback: Value,
        index: usize,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        let Some(value) = self.iterator_helper_step_for_helper(p, source, args)? else {
            self.mark_iterator_done(iterator);
            return self
                .iterator_result(Value::UNDEFINED, true)
                .map_err(Into::into);
        };
        let mapped = self.call_value(
            p,
            callback,
            Value::UNDEFINED,
            &[value, Value::number(index as f64)],
        )?;
        self.update_iterator_helper(
            iterator,
            IteratorHelper::Map {
                callback,
                index: index + 1,
            },
        );
        self.iterator_result(mapped, false).map_err(Into::into)
    }

    pub(super) fn iterator_helper_filter(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        callback: Value,
        mut index: usize,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        loop {
            let Some(value) = self.iterator_helper_step_for_helper(p, source, args)? else {
                self.mark_iterator_done(iterator);
                return self
                    .iterator_result(Value::UNDEFINED, true)
                    .map_err(Into::into);
            };
            let selected = self.call_value(
                p,
                callback,
                Value::UNDEFINED,
                &[value, Value::number(index as f64)],
            )?;
            index += 1;
            if self.truthy(selected) {
                self.update_iterator_helper(iterator, IteratorHelper::Filter { callback, index });
                return self.iterator_result(value, false).map_err(Into::into);
            }
        }
    }

    pub(super) fn iterator_helper_take(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        remaining: f64,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        if remaining <= 0.0 {
            self.mark_iterator_done(iterator);
            self.iterator_close(p, source)?;
            return self
                .iterator_result(Value::UNDEFINED, true)
                .map_err(Into::into);
        }
        let Some(value) = self.iterator_helper_step_for_helper(p, source, args)? else {
            self.mark_iterator_done(iterator);
            return self
                .iterator_result(Value::UNDEFINED, true)
                .map_err(Into::into);
        };
        self.update_iterator_helper(
            iterator,
            IteratorHelper::Take {
                remaining: remaining - 1.0,
            },
        );
        self.iterator_result(value, false).map_err(Into::into)
    }

    pub(super) fn iterator_helper_drop(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        mut remaining: f64,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        while remaining > 0.0 {
            if self
                .iterator_helper_step_for_helper(p, source, args)?
                .is_none()
            {
                self.mark_iterator_done(iterator);
                return self
                    .iterator_result(Value::UNDEFINED, true)
                    .map_err(Into::into);
            }
            remaining -= 1.0;
        }
        let Some(value) = self.iterator_helper_step_for_helper(p, source, args)? else {
            self.mark_iterator_done(iterator);
            return self
                .iterator_result(Value::UNDEFINED, true)
                .map_err(Into::into);
        };
        self.update_iterator_helper(iterator, IteratorHelper::Drop { remaining });
        self.iterator_result(value, false).map_err(Into::into)
    }

    pub(super) fn iterator_helper_flat_map(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        source: Value,
        callback: Value,
        mut index: usize,
        mut inner: Option<Value>,
        args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        loop {
            if let Some(current) = inner.take() {
                let inner_step = self
                    .iterator_helper_step(p, current, &[])
                    .map_err(IteratorHelperFailure::Abrupt)?;
                if let Some(value) = inner_step {
                    inner = Some(current);
                    self.update_iterator_helper(
                        iterator,
                        IteratorHelper::FlatMap {
                            callback,
                            index,
                            inner,
                        },
                    );
                    return self.iterator_result(value, false).map_err(Into::into);
                }
            }
            let Some(value) = self.iterator_helper_step_for_helper(p, source, args)? else {
                self.mark_iterator_done(iterator);
                return self
                    .iterator_result(Value::UNDEFINED, true)
                    .map_err(Into::into);
            };
            let mapped = self.call_value(
                p,
                callback,
                Value::UNDEFINED,
                &[value, Value::number(index as f64)],
            )?;
            index += 1;
            if !self.is_object_like(mapped) {
                return Err(self
                    .type_error(p, "flatMap result is not an object".into())
                    .into());
            }
            let next_inner = self.iterator_from(p, &[mapped])?;
            inner = Some(self.iterator_record(p, next_inner)?);
        }
    }

    pub(super) fn iterator_helper_concat(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        items: Vec<Value>,
        methods: Vec<Value>,
        opened: Vec<Option<Value>>,
        mut next_item: usize,
        mut active: Option<Value>,
        _args: &[Value],
    ) -> Result<Value, IteratorHelperFailure> {
        let mut opened = opened;
        loop {
            if let Some(current) = active.take() {
                if let Some(value) = self.iterator_helper_step_for_helper(p, current, &[])? {
                    active = Some(current);
                    self.update_iterator_helper(
                        iterator,
                        IteratorHelper::Concat {
                            items,
                            methods,
                            opened,
                            next_item,
                            active,
                        },
                    );
                    return self.iterator_result(value, false).map_err(Into::into);
                }
                next_item += 1;
            }
            let Some(iterable) = items.get(next_item).copied() else {
                self.mark_iterator_done(iterator);
                return self
                    .iterator_result(Value::UNDEFINED, true)
                    .map_err(Into::into);
            };
            let Some(next) = methods.get(next_item).copied() else {
                return Err(self
                    .type_error(p, "Iterator.concat state is invalid".into())
                    .into());
            };
            if !self.is_function(next) {
                return Err(self
                    .type_error(p, "iterator method is not callable".into())
                    .into());
            }
            let opened_iterator = self.call_value(p, next, iterable, &[])?;
            if !self.is_object_like(opened_iterator) {
                return Err(self
                    .type_error(p, "iterator method did not return an object".into())
                    .into());
            }
            let next_atom = self.runtime_atoms.next;
            let next_method = self.get_property(p, opened_iterator, next_atom)?;
            if !self.is_function(next_method) {
                return Err(self
                    .type_error(p, "iterator next method is not callable".into())
                    .into());
            }
            if let Some(slot) = opened.get_mut(next_item) {
                *slot = Some(opened_iterator);
            }
            let protocol = self.protocol_iterator(opened_iterator, next_method)?;
            active = Some(protocol);
        }
    }

    pub(in crate::vm) fn iterator_prototype_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(
            native,
            Native::IteratorMap
                | Native::IteratorFilter
                | Native::IteratorTake
                | Native::IteratorDrop
                | Native::IteratorFlatMap
        ) {
            return self.iterator_lazy_method(p, native, receiver, args);
        }
        self.iterator_terminal_method(p, native, receiver, args)
    }

    pub(super) fn iterator_lazy_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_object_like(receiver) {
            return Err(self.type_error(p, "iterator helper receiver is not an object".into()));
        }
        let (kind, helper) = match native {
            Native::IteratorMap | Native::IteratorFilter | Native::IteratorFlatMap => {
                let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
                if !self.is_function(callback) {
                    return self.close_iterator_argument(
                        p,
                        receiver,
                        "iterator helper callback is not callable",
                    );
                }
                let helper = match native {
                    Native::IteratorMap => IteratorHelper::Map { callback, index: 0 },
                    Native::IteratorFilter => IteratorHelper::Filter { callback, index: 0 },
                    _ => IteratorHelper::FlatMap {
                        callback,
                        index: 0,
                        inner: None,
                    },
                };
                let kind = match native {
                    Native::IteratorMap => IteratorKind::Map,
                    Native::IteratorFilter => IteratorKind::Filter,
                    _ => IteratorKind::FlatMap,
                };
                (kind, helper)
            }
            Native::IteratorTake | Native::IteratorDrop => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                let count = match self.to_number(p, value) {
                    Ok(count) => count,
                    Err(error) => {
                        let _ = self.iterator_close(p, receiver);
                        return Err(error);
                    }
                };
                if count.is_nan() || count.trunc() < 0.0 {
                    let _ = self.iterator_close(p, receiver);
                    return Err(self.range_error(p, "iterator limit must not be negative".into()));
                }
                let count = count.trunc();
                let helper = if native == Native::IteratorTake {
                    IteratorHelper::Take { remaining: count }
                } else {
                    IteratorHelper::Drop { remaining: count }
                };
                let kind = if native == Native::IteratorTake {
                    IteratorKind::Take
                } else {
                    IteratorKind::Drop
                };
                (kind, helper)
            }
            _ => unreachable!(),
        };
        let source = self.iterator_get_direct(p, receiver)?;
        self.iterator_helper(p, source, kind, helper)
    }

    pub(super) fn close_iterator_argument(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        message: &str,
    ) -> Result<Value, JsError> {
        if self.is_object_like(receiver) {
            let _ = self.iterator_close(p, receiver);
        }
        Err(self.type_error(p, message.into()))
    }
}
