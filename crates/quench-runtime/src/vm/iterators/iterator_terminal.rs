//! iterator protocol: iterator terminal.

use super::*;

impl Vm {
    pub(in crate::vm) fn iterator_static_method(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            IteratorNative::IteratorZip => return self.iterator_zip(p, false, args),
            IteratorNative::IteratorZipKeyed => return self.iterator_zip(p, true, args),
            IteratorNative::IteratorConcat => {}
            IteratorNative::IteratorNext |
            IteratorNative::StringIteratorNext |
            IteratorNative::RegExpStringIteratorNext |
            IteratorNative::IteratorProtocolNext |
            IteratorNative::IteratorProtocolReturn |
            IteratorNative::IteratorFrom |
            IteratorNative::IteratorDispose |
            IteratorNative::IteratorHelperNext |
            IteratorNative::IteratorHelperReturn |
            IteratorNative::IteratorMap |
            IteratorNative::IteratorFilter |
            IteratorNative::IteratorTake |
            IteratorNative::IteratorDrop |
            IteratorNative::IteratorFlatMap |
            IteratorNative::IteratorReduce |
            IteratorNative::IteratorToArray |
            IteratorNative::IteratorForEach |
            IteratorNative::IteratorEvery |
            IteratorNative::IteratorFind |
            IteratorNative::IteratorSome |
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
            IteratorNative::AsyncGeneratorThrow => {
                return Err(self.expected_error(p, Expected::UnsupportedIteratorStaticMethod));
            }
        }
        let iterator_symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Iterator)
            .ok_or_else(|| self.expected_error(p, Expected::SymbolIteratorIsUnavailable))?;
        let (items, methods) = self.concat_items(p, args, iterator_symbol)?;
        let opened = vec![None; items.len()];
        self.iterator_helper(
            p,
            Value::UNDEFINED,
            IteratorKind::Concat,
            IteratorHelper::Concat {
                items,
                methods,
                opened,
                next_item: 0,
                active: None,
            },
        )
    }

    /// The items of `Iterator.concat(...args)`, each with the `[Symbol.iterator]` method it is
    /// iterated by (`iterator_symbol`).
    fn concat_items(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        iterator_symbol: Value,
    ) -> Result<(Vec<Value>, Vec<Value>), JsError> {
        let mut items = Vec::with_capacity(args.len());
        let mut methods = Vec::with_capacity(args.len());
        for iterable in args {
            self.require_object(p, *iterable, Expected::IteratorConcatRequiresAnObject)?;
            let method = self.get_index(p, *iterable, iterator_symbol)?;
            if !self.is_function(method) {
                return Err(
                    self.expected_error(p, Expected::IteratorConcatIteratorMethodIsNotCallable)
                );
            }
            items.push(*iterable);
            methods.push(method);
        }
        Ok((items, methods))
    }

    pub(super) fn iterator_terminal_method(
        &mut self,
        p: &ResidualProgram,
        native: IteratorNative,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let consumer = match native {
            IteratorNative::IteratorReduce => IteratorConsumer::Reduce,
            IteratorNative::IteratorToArray => IteratorConsumer::ToArray,
            IteratorNative::IteratorForEach => IteratorConsumer::ForEach,
            IteratorNative::IteratorEvery => IteratorConsumer::Every,
            IteratorNative::IteratorFind => IteratorConsumer::Find,
            IteratorNative::IteratorSome => IteratorConsumer::Some,
            IteratorNative::IteratorNext |
            IteratorNative::StringIteratorNext |
            IteratorNative::RegExpStringIteratorNext |
            IteratorNative::IteratorProtocolNext |
            IteratorNative::IteratorProtocolReturn |
            IteratorNative::IteratorFrom |
            IteratorNative::IteratorDispose |
            IteratorNative::IteratorHelperNext |
            IteratorNative::IteratorHelperReturn |
            IteratorNative::IteratorMap |
            IteratorNative::IteratorFilter |
            IteratorNative::IteratorTake |
            IteratorNative::IteratorDrop |
            IteratorNative::IteratorFlatMap |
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
            IteratorNative::AsyncGeneratorThrow => unreachable!("not a terminal iterator consumer"),
        };
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !matches!(consumer, IteratorConsumer::ToArray) && !self.is_function(callback) {
            return self.close_iterator_argument(p, receiver, "iterator callback is not callable");
        }
        let iterator = self.iterator_get_direct(p, receiver)?;
        let initial = (consumer == IteratorConsumer::Reduce)
            .then(|| args.get(1).copied())
            .flatten();
        self.consume_iterator(p, consumer, iterator, callback, initial)
    }

    pub(super) fn consume_iterator(
        &mut self,
        p: &ResidualProgram,
        consumer: IteratorConsumer,
        iterator: Value,
        callback: Value,
        initial: Option<Value>,
    ) -> Result<Value, JsError> {
        let iterator_root = self.heap.root(iterator);
        let callback_root = self.heap.root(callback);
        let value_root = self.heap.root(Value::UNDEFINED);
        let accumulator = initial.map(|value| self.heap.root(value));
        let mut roots = ConsumeRoots {
            iterator_root,
            callback_root,
            value_root,
            accumulator,
            values: Vec::new(),
        };
        let result = match self.consume_loop(p, consumer, &mut roots) {
            Ok(Some(value)) => Ok(value),
            Ok(None) => self.consume_finish(p, consumer, roots.accumulator, &roots.values),
            Err(error) => Err(error),
        };
        for root in roots.values.into_iter().chain(roots.accumulator) {
            self.heap.release_root(root);
        }
        self.heap.release_root(value_root);
        self.heap.release_root(callback_root);
        self.heap.release_root(iterator_root);
        result
    }

    /// Steps the iterator to its end, handing each value to `consume_value`; `Some` is the
    /// consumer's answer once it settles early.
    fn consume_loop(
        &mut self,
        p: &ResidualProgram,
        consumer: IteratorConsumer,
        roots: &mut ConsumeRoots,
    ) -> Result<Option<Value>, JsError> {
        let mut index = 0usize;
        loop {
            let iterator = self.heap.root_value(roots.iterator_root).unwrap();
            let Some(value) = self.iterator_helper_step(p, iterator, &[])? else {
                return Ok(None);
            };
            self.heap.update_root(roots.value_root, value);
            if let Some(answer) = self.consume_value(p, consumer, roots, value, index)? {
                return Ok(Some(answer));
            }
            index += 1;
        }
    }

    /// Hands one value of the iterator to the consumer.
    fn consume_value(
        &mut self,
        p: &ResidualProgram,
        consumer: IteratorConsumer,
        roots: &mut ConsumeRoots,
        value: Value,
        index: usize,
    ) -> Result<Option<Value>, JsError> {
        let iterator = self.heap.root_value(roots.iterator_root).unwrap();
        let callback = self.heap.root_value(roots.callback_root).unwrap();
        match consumer {
            IteratorConsumer::ToArray => roots.values.push(self.heap.root(value)),
            IteratorConsumer::Reduce => self.consume_reduce(p, roots, value, index)?,
            IteratorConsumer::ForEach => {
                self.call_iterator_callback(
                    p,
                    iterator,
                    callback,
                    &[value, Value::number(index as f64)],
                )?;
            }
            IteratorConsumer::Every | IteratorConsumer::Some | IteratorConsumer::Find => {
                let selected = self.call_iterator_callback(
                    p,
                    iterator,
                    callback,
                    &[value, Value::number(index as f64)],
                )?;
                return self.consume_settled(p, consumer, roots, selected);
            }
        }
        Ok(None)
    }

    /// One reduce step: the first value becomes the accumulator, and each later one is folded in
    /// by the callback.
    fn consume_reduce(
        &mut self,
        p: &ResidualProgram,
        roots: &mut ConsumeRoots,
        value: Value,
        index: usize,
    ) -> Result<(), JsError> {
        if let Some(root) = roots.accumulator {
            let iterator = self.heap.root_value(roots.iterator_root).unwrap();
            let callback = self.heap.root_value(roots.callback_root).unwrap();
            let current = self.heap.root_value(root).unwrap();
            let next = self.call_iterator_callback(
                p,
                iterator,
                callback,
                &[current, value, Value::number(index as f64)],
            )?;
            self.heap.update_root(root, next);
        } else {
            roots.accumulator = Some(self.heap.root(value));
        }
        Ok(())
    }

    /// The answer of an every, some or find step whose callback gave `selected`, when that
    /// settles the consumer: the iterator is closed and the answer returned.
    fn consume_settled(
        &mut self,
        p: &ResidualProgram,
        consumer: IteratorConsumer,
        roots: &mut ConsumeRoots,
        selected: Value,
    ) -> Result<Option<Value>, JsError> {
        let done = matches!(
            (consumer, self.truthy(selected)),
            (IteratorConsumer::Every, false)
                | (IteratorConsumer::Some, true)
                | (IteratorConsumer::Find, true)
        );
        if !done {
            return Ok(None);
        }
        let iterator = self.heap.root_value(roots.iterator_root).unwrap();
        self.iterator_close(p, iterator)?;
        Ok(Some(match consumer {
            IteratorConsumer::Every => Value::FALSE,
            IteratorConsumer::Some => Value::TRUE,
            IteratorConsumer::Find => self.heap.root_value(roots.value_root).unwrap(),
            _ => unreachable!(),
        }))
    }

    /// The consumer's answer once its iterator has ended without settling it.
    fn consume_finish(
        &mut self,
        p: &ResidualProgram,
        consumer: IteratorConsumer,
        accumulator: Option<RootId>,
        values: &[RootId],
    ) -> Result<Value, JsError> {
        match consumer {
            IteratorConsumer::Reduce => accumulator
                .and_then(|root| self.heap.root_value(root))
                .ok_or_else(|| {
                    self.expected_error(p, Expected::ReduceOfEmptyIteratorWithNoInitialValue)
                }),
            IteratorConsumer::ToArray => {
                let array = self.array_create(p, values.len())?;
                let array_root = self.heap.root(array);
                let result = (|| {
                    for (index, root) in values.iter().copied().enumerate() {
                        let array = self.heap.root_value(array_root).unwrap();
                        let value = self.heap.root_value(root).unwrap();
                        self.create_data_property_or_throw(p, array, index, value)?;
                    }
                    Ok(self.heap.root_value(array_root).unwrap())
                })();
                self.heap.release_root(array_root);
                result
            }
            IteratorConsumer::ForEach => Ok(Value::UNDEFINED),
            IteratorConsumer::Every => Ok(Value::TRUE),
            IteratorConsumer::Some => Ok(Value::FALSE),
            IteratorConsumer::Find => Ok(Value::UNDEFINED),
        }
    }

    pub(super) fn call_iterator_callback(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        callback: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match self.call_value(p, callback, Value::UNDEFINED, args) {
            Ok(value) => Ok(value),
            Err(error) => {
                let _ = self.iterator_close(p, iterator);
                Err(error)
            }
        }
    }

    pub(in crate::vm) fn iterator_dispose(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if receiver.is_null() || receiver.is_undefined() {
            return Err(self.expected_error(p, Expected::IteratorPrototypeSymbolDispose));
        }
        let return_atom = self.atom.runtime.iterator_return;
        let method = self.get_property(p, receiver, return_atom)?;
        if method.is_null() || method.is_undefined() {
            return Ok(Value::UNDEFINED);
        }
        if !self.is_function(method) {
            return Err(self.expected_error(p, Expected::IteratorReturnMethodIsNotCallable));
        }
        self.call_value(p, method, receiver, &[])?;
        Ok(Value::UNDEFINED)
    }
}

/// The roots of one `consume_iterator` call: the iterator, its callback, the value in hand, the
/// reduce accumulator and the collected values of a `toArray`.
struct ConsumeRoots {
    iterator_root: RootId,
    callback_root: RootId,
    value_root: RootId,
    accumulator: Option<RootId>,
    values: Vec<RootId>,
}
