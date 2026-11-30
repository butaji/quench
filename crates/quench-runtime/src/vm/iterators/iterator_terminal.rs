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
        let iterator_root = self.heap.root(iterator);
        let callback_root = self.heap.root(callback);
        let value_root = self.heap.root(Value::UNDEFINED);
        let mut accumulator = initial.map(|value| self.heap.root(value));
        let mut values = Vec::new();
        let result = (|| {
            let mut index = 0usize;
            loop {
                let iterator = self.heap.root_value(iterator_root).unwrap();
                let Some(value) = self.iterator_helper_step(p, iterator, &[])? else {
                    break;
                };
                self.heap.update_root(value_root, value);
                let callback = self.heap.root_value(callback_root).unwrap();
                match consumer {
                    IteratorConsumer::ToArray => values.push(self.heap.root(value)),
                    IteratorConsumer::Reduce => {
                        if let Some(root) = accumulator {
                            let current = self.heap.root_value(root).unwrap();
                            let next = self.call_iterator_callback(
                                p,
                                iterator,
                                callback,
                                &[current, value, Value::number(index as f64)],
                            )?;
                            self.heap.update_root(root, next);
                        } else {
                            accumulator = Some(self.heap.root(value));
                        }
                    }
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
                        let done = matches!(
                            (consumer, self.truthy(selected)),
                            (IteratorConsumer::Every, false)
                                | (IteratorConsumer::Some, true)
                                | (IteratorConsumer::Find, true)
                        );
                        if done {
                            let iterator = self.heap.root_value(iterator_root).unwrap();
                            self.iterator_close(p, iterator)?;
                            return Ok(match consumer {
                                IteratorConsumer::Every => Value::FALSE,
                                IteratorConsumer::Some => Value::TRUE,
                                IteratorConsumer::Find => self.heap.root_value(value_root).unwrap(),
                                _ => unreachable!(),
                            });
                        }
                    }
                }
                index += 1;
            }
            match consumer {
                IteratorConsumer::Reduce => accumulator
                    .and_then(|root| self.heap.root_value(root))
                    .ok_or_else(|| {
                        self.type_error(p, "reduce of empty iterator with no initial value".into())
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
        })();
        for root in values.into_iter().chain(accumulator) {
            self.heap.release_root(root);
        }
        self.heap.release_root(value_root);
        self.heap.release_root(callback_root);
        self.heap.release_root(iterator_root);
        result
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
