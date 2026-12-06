//! iterator protocol: iterator terminal.

use super::*;

impl Vm {
    pub(in crate::vm) fn iterator_static_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::IteratorZip || native == Native::IteratorZipKeyed {
            return self.iterator_zip(p, native == Native::IteratorZipKeyed, args);
        }
        if native != Native::IteratorConcat {
            return Err(self.type_error(p, "unsupported Iterator static method".into()));
        }
        let iterator_symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Iterator)
            .ok_or_else(|| self.type_error(p, "Symbol.iterator is unavailable".into()))?;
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
            if !self.is_object_like(*iterable) {
                return Err(self.type_error(p, "Iterator.concat requires an object".into()));
            }
            let method = self.get_index(p, *iterable, iterator_symbol)?;
            if !self.is_function(method) {
                return Err(
                    self.type_error(p, "Iterator.concat iterator method is not callable".into())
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
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let consumer = match native {
            Native::IteratorReduce => IteratorConsumer::Reduce,
            Native::IteratorToArray => IteratorConsumer::ToArray,
            Native::IteratorForEach => IteratorConsumer::ForEach,
            Native::IteratorEvery => IteratorConsumer::Every,
            Native::IteratorFind => IteratorConsumer::Find,
            Native::IteratorSome => IteratorConsumer::Some,
            _ => unreachable!(),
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
        let iterator_root = self.core.heap.root(iterator);
        let callback_root = self.core.heap.root(callback);
        let value_root = self.core.heap.root(Value::UNDEFINED);
        let accumulator = initial.map(|value| self.core.heap.root(value));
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
            self.core.heap.release_root(root);
        }
        self.core.heap.release_root(value_root);
        self.core.heap.release_root(callback_root);
        self.core.heap.release_root(iterator_root);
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
            let iterator = self.core.heap.root_value(roots.iterator_root).unwrap();
            let Some(value) = self.iterator_helper_step(p, iterator, &[])? else {
                return Ok(None);
            };
            self.core.heap.update_root(roots.value_root, value);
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
        let iterator = self.core.heap.root_value(roots.iterator_root).unwrap();
        let callback = self.core.heap.root_value(roots.callback_root).unwrap();
        match consumer {
            IteratorConsumer::ToArray => roots.values.push(self.core.heap.root(value)),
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
            let iterator = self.core.heap.root_value(roots.iterator_root).unwrap();
            let callback = self.core.heap.root_value(roots.callback_root).unwrap();
            let current = self.core.heap.root_value(root).unwrap();
            let next = self.call_iterator_callback(
                p,
                iterator,
                callback,
                &[current, value, Value::number(index as f64)],
            )?;
            self.core.heap.update_root(root, next);
        } else {
            roots.accumulator = Some(self.core.heap.root(value));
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
        let iterator = self.core.heap.root_value(roots.iterator_root).unwrap();
        self.iterator_close(p, iterator)?;
        Ok(Some(match consumer {
            IteratorConsumer::Every => Value::FALSE,
            IteratorConsumer::Some => Value::TRUE,
            IteratorConsumer::Find => self.core.heap.root_value(roots.value_root).unwrap(),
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
                .and_then(|root| self.core.heap.root_value(root))
                .ok_or_else(|| {
                    self.type_error(p, "reduce of empty iterator with no initial value".into())
                }),
            IteratorConsumer::ToArray => {
                let array = self.array_create(p, values.len())?;
                let array_root = self.core.heap.root(array);
                let result = (|| {
                    for (index, root) in values.iter().copied().enumerate() {
                        let array = self.core.heap.root_value(array_root).unwrap();
                        let value = self.core.heap.root_value(root).unwrap();
                        self.create_data_property_or_throw(p, array, index, value)?;
                    }
                    Ok(self.core.heap.root_value(array_root).unwrap())
                })();
                self.core.heap.release_root(array_root);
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
            return Err(self.type_error(p, "Iterator.prototype[Symbol.dispose]".into()));
        }
        let return_atom = self.intern_atom("return");
        let method = self.get_property(p, receiver, return_atom)?;
        if method.is_null() || method.is_undefined() {
            return Ok(Value::UNDEFINED);
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "iterator return method is not callable".into()));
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
