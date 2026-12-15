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
            inner = Some(self.iterator_flat_map_inner(p, callback, value, index)?);
            index += 1;
        }
    }

    /// The record of the iterator `callback(value, index)` maps a FlatMap's `value` to.
    fn iterator_flat_map_inner(
        &mut self,
        p: &ResidualProgram,
        callback: Value,
        value: Value,
        index: usize,
    ) -> Result<Value, IteratorHelperFailure> {
        let mapped = self.call_value(
            p,
            callback,
            Value::UNDEFINED,
            &[value, Value::number(index as f64)],
        )?;
        self.require_object(p, mapped, Expected::FlatMapResultIsNotAnObject)?;
        let next_inner = self.iterator_from(p, &[mapped])?;
        Ok(self.iterator_record(p, next_inner)?)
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
            let Some((iterable, next)) = self.concat_input(p, &items, &methods, next_item)? else {
                self.mark_iterator_done(iterator);
                return self
                    .iterator_result(Value::UNDEFINED, true)
                    .map_err(Into::into);
            };
            let protocol = self.iterator_concat_open(p, next, iterable, next_item, &mut opened)?;
            active = Some(protocol);
        }
    }

    /// The `next_item`th input of a concat and its opening method, or `None` past the last input.
    fn concat_input(
        &mut self,
        p: &ResidualProgram,
        items: &[Value],
        methods: &[Value],
        next_item: usize,
    ) -> Result<Option<(Value, Value)>, IteratorHelperFailure> {
        let Some(iterable) = items.get(next_item).copied() else {
            return Ok(None);
        };
        let Some(next) = methods.get(next_item).copied() else {
            return Err(self.expected_error(p, Expected::IteratorConcatStateIsInvalid)
                .into());
        };
        Ok(Some((iterable, next)))
    }

    /// Opens `iterable`, the `next_item`th input of a concat, with its `next` method, and records
    /// the opened iterator in `opened`; the result is the protocol record that steps it.
    fn iterator_concat_open(
        &mut self,
        p: &ResidualProgram,
        next: Value,
        iterable: Value,
        next_item: usize,
        opened: &mut [Option<Value>],
    ) -> Result<Value, IteratorHelperFailure> {
        if !self.is_function(next) {
            return Err(self.expected_error(p, Expected::IteratorMethodIsNotCallable)
                .into());
        }
        let opened_iterator = self.call_value(p, next, iterable, &[])?;
        self.require_object(p, opened_iterator, Expected::IteratorMethodDidNotReturnAnObject)?;
        let next_atom = self.atom.runtime.next;
        let next_method = self.get_property(p, opened_iterator, next_atom)?;
        if !self.is_function(next_method) {
            return Err(self.expected_error(p, Expected::IteratorNextMethodIsNotCallable)
                .into());
        }
        if let Some(slot) = opened.get_mut(next_item) {
            *slot = Some(opened_iterator);
        }
        let protocol = self.protocol_iterator(opened_iterator, next_method)?;
        Ok(protocol)
    }

    pub(in crate::vm) fn iterator_prototype_method(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            IteratorNative::IteratorMap
            | IteratorNative::IteratorFilter
            | IteratorNative::IteratorTake
            | IteratorNative::IteratorDrop
            | IteratorNative::IteratorFlatMap => {
                self.iterator_lazy_method(p, native, receiver, args)
            }
            IteratorNative::IteratorReduce
            | IteratorNative::IteratorToArray
            | IteratorNative::IteratorForEach
            | IteratorNative::IteratorEvery
            | IteratorNative::IteratorFind
            | IteratorNative::IteratorSome => {
                self.iterator_terminal_method(p, native, receiver, args)
            }
            IteratorNative::IteratorNext |
            IteratorNative::StringIteratorNext |
            IteratorNative::RegExpStringIteratorNext |
            IteratorNative::IteratorProtocolNext |
            IteratorNative::IteratorProtocolReturn |
            IteratorNative::IteratorFrom |
            IteratorNative::IteratorDispose |
            IteratorNative::IteratorHelperNext |
            IteratorNative::IteratorHelperReturn |
            IteratorNative::IteratorConcat |
            IteratorNative::IteratorZip |
            IteratorNative::IteratorZipKeyed |
            IteratorNative::IteratorPrototypeConstructorGetter |
            IteratorNative::IteratorPrototypeToStringTagGetter |
            IteratorNative::IteratorPrototypeConstructorSetter |
            IteratorNative::IteratorPrototypeToStringTagSetter |
            IteratorNative::ArrayIteratorNext |
            IteratorNative::IteratorClose |
            IteratorNative::IteratorSelf |
            IteratorNative::AsyncIteratorSelf |
            IteratorNative::IteratorReturn |
            IteratorNative::IteratorThrow |
            IteratorNative::GeneratorNext |
            IteratorNative::GeneratorReturn |
            IteratorNative::GeneratorThrow |
            IteratorNative::AsyncGeneratorNext |
            IteratorNative::AsyncGeneratorReturn |
            IteratorNative::AsyncGeneratorThrow => Err(JsError("invalid Iterator.prototype native".into())),
        }
    }

    pub(super) fn iterator_lazy_method(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_object(p, receiver, Expected::IteratorHelperReceiverIsNotAnObject)?;
        let (kind, helper) = match native {
            IteratorNative::IteratorMap
            | IteratorNative::IteratorFilter
            | IteratorNative::IteratorFlatMap => {
                let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
                if !self.is_function(callback) {
                    return self.close_iterator_argument(
                        p,
                        receiver,
                        "iterator helper callback is not callable",
                    );
                }
                lazy_callback_helper(native, callback)
            }
            IteratorNative::IteratorTake | IteratorNative::IteratorDrop => {
                self.lazy_limit_helper(p, receiver, native, args)?
            }
            IteratorNative::IteratorNext |
            IteratorNative::StringIteratorNext |
            IteratorNative::RegExpStringIteratorNext |
            IteratorNative::IteratorProtocolNext |
            IteratorNative::IteratorProtocolReturn |
            IteratorNative::IteratorFrom |
            IteratorNative::IteratorDispose |
            IteratorNative::IteratorHelperNext |
            IteratorNative::IteratorHelperReturn |
            IteratorNative::IteratorReduce |
            IteratorNative::IteratorToArray |
            IteratorNative::IteratorForEach |
            IteratorNative::IteratorEvery |
            IteratorNative::IteratorFind |
            IteratorNative::IteratorSome |
            IteratorNative::IteratorConcat |
            IteratorNative::IteratorZip |
            IteratorNative::IteratorZipKeyed |
            IteratorNative::IteratorPrototypeConstructorGetter |
            IteratorNative::IteratorPrototypeToStringTagGetter |
            IteratorNative::IteratorPrototypeConstructorSetter |
            IteratorNative::IteratorPrototypeToStringTagSetter |
            IteratorNative::ArrayIteratorNext |
            IteratorNative::IteratorClose |
            IteratorNative::IteratorSelf |
            IteratorNative::AsyncIteratorSelf |
            IteratorNative::IteratorReturn |
            IteratorNative::IteratorThrow |
            IteratorNative::GeneratorNext |
            IteratorNative::GeneratorReturn |
            IteratorNative::GeneratorThrow |
            IteratorNative::AsyncGeneratorNext |
            IteratorNative::AsyncGeneratorReturn |
            IteratorNative::AsyncGeneratorThrow => unreachable!("not a lazy iterator helper"),
        };
        let source = self.iterator_get_direct(p, receiver)?;
        self.iterator_helper(p, source, kind, helper)
    }

    /// The helper of `Iterator.prototype.take` or `drop` (`native`) with the limit in `args`: a
    /// negative or NaN limit closes `receiver` and throws.
    fn lazy_limit_helper(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        native: IteratorNative,
        args: &[Value],
    ) -> Result<(IteratorKind, IteratorHelper), JsError> {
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
        let helper = if native == IteratorNative::IteratorTake {
            IteratorHelper::Take { remaining: count }
        } else {
            IteratorHelper::Drop { remaining: count }
        };
        let kind = if native == IteratorNative::IteratorTake {
            IteratorKind::Take
        } else {
            IteratorKind::Drop
        };
        Ok((kind, helper))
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

/// The helper of `Iterator.prototype.map`, `filter` or `flatMap` (`native`) over `callback`.
fn lazy_callback_helper(native: IteratorNative, callback: Value) -> (IteratorKind, IteratorHelper) {
    match native {
        IteratorNative::IteratorMap => (
            IteratorKind::Map,
            IteratorHelper::Map { callback, index: 0 },
        ),
        IteratorNative::IteratorFilter => (
            IteratorKind::Filter,
            IteratorHelper::Filter { callback, index: 0 },
        ),
        IteratorNative::IteratorFlatMap => (
            IteratorKind::FlatMap,
            IteratorHelper::FlatMap {
                callback,
                index: 0,
                inner: None,
            },
        ),
        IteratorNative::IteratorNext |
        IteratorNative::StringIteratorNext |
        IteratorNative::RegExpStringIteratorNext |
        IteratorNative::IteratorProtocolNext |
        IteratorNative::IteratorProtocolReturn |
        IteratorNative::IteratorFrom |
        IteratorNative::IteratorDispose |
        IteratorNative::IteratorHelperNext |
        IteratorNative::IteratorHelperReturn |
        IteratorNative::IteratorTake |
        IteratorNative::IteratorDrop |
        IteratorNative::IteratorReduce |
        IteratorNative::IteratorToArray |
        IteratorNative::IteratorForEach |
        IteratorNative::IteratorEvery |
        IteratorNative::IteratorFind |
        IteratorNative::IteratorSome |
        IteratorNative::IteratorConcat |
        IteratorNative::IteratorZip |
        IteratorNative::IteratorZipKeyed |
        IteratorNative::IteratorPrototypeConstructorGetter |
        IteratorNative::IteratorPrototypeToStringTagGetter |
        IteratorNative::IteratorPrototypeConstructorSetter |
        IteratorNative::IteratorPrototypeToStringTagSetter |
        IteratorNative::ArrayIteratorNext |
        IteratorNative::IteratorClose |
        IteratorNative::IteratorSelf |
        IteratorNative::AsyncIteratorSelf |
        IteratorNative::IteratorReturn |
        IteratorNative::IteratorThrow |
        IteratorNative::GeneratorNext |
        IteratorNative::GeneratorReturn |
        IteratorNative::GeneratorThrow |
        IteratorNative::AsyncGeneratorNext |
        IteratorNative::AsyncGeneratorReturn |
        IteratorNative::AsyncGeneratorThrow => unreachable!("not a lazy callback helper"),
    }
}
