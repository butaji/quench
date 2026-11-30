//! embedding API: object introspection.

use super::*;

impl Vm {
    pub(crate) fn embedding_heap_memory_composition(&self) -> crate::HeapMemoryComposition {
        self.heap.memory_composition()
    }

    pub(crate) fn embedding_objects_with_prototype(&self, prototype: Value) -> Vec<Value> {
        self.heap.objects_with_prototype(prototype)
    }

    pub(in crate::vm) fn boxed_primitive_value(&self, value: Value) -> Option<Value> {
        self.object_data(value)?.boxed_primitive()
    }

    pub(in crate::vm) fn boxed_primitive_data(
        &self,
        value: Value,
    ) -> Option<(crate::BuiltinBrand, Value)> {
        let payload = self.boxed_primitive_value(value)?;
        use crate::BuiltinBrand as B;
        let brand = match self.heap.get(payload) {
            _ if self.heap.is_string(payload) => B::StringObject,
            _ if self.heap.is_symbol(payload) => B::SymbolObject,
            Some(Cell::BigInt(_)) => B::BigIntObject,
            _ if payload.as_bool().is_some() => B::BooleanObject,
            _ if payload.as_number().is_some() => B::NumberObject,
            _ => unreachable!("primitive wrapper contains primitive data"),
        };
        Some((brand, payload))
    }

    pub(crate) fn embedding_host_weak_root(&mut self, target: RootId) -> Result<RootId, JsError> {
        let value = self.embedding_value(target)?;
        let target = self
            .heap
            .weak_handle(value)
            .ok_or_else(|| JsError("host weak reference requires a live heap value".into()))?;
        // The existing WeakRef cell owns target pruning before slot reuse. This
        // private cell has no guest prototype and never adds a kept object.
        let reference = self.heap.alloc(Cell::WeakRef {
            object: Box::new(Self::empty_object(Value::NULL)),
            target: Some(target),
        });
        Ok(self.heap.root(reference))
    }

    pub(crate) fn embedding_collection_epoch(&self) -> u64 {
        self.heap.collection_epoch()
    }

    pub(crate) fn embedding_host_weak_value(&self, reference: RootId) -> Option<Value> {
        self.heap.weak_reference_value(reference)
    }

    pub(crate) fn embedding_weak_map_get(
        &self,
        map: RootId,
        key: RootId,
    ) -> Result<Value, JsError> {
        let map = self.embedding_value(map)?;
        let key = self.embedding_value(key)?;
        let Some(Cell::WeakMap { entries, .. }) = self.heap.get(map) else {
            return Err(JsError("WeakMap method receiver is not a WeakMap".into()));
        };
        Ok(entries.get(key).unwrap_or(Value::UNDEFINED))
    }

    pub(crate) fn embedding_has_builtin_brand(
        &self,
        root: RootId,
        brand: crate::BuiltinBrand,
    ) -> Result<bool, JsError> {
        use crate::BuiltinBrand as B;
        let value = self.embedding_value(root)?;
        let cell = self.heap.get(value);
        Ok(match brand {
            B::External => self
                .heap
                .object(value)
                .and_then(Object::external_address)
                .is_some(),
            B::Date => matches!(cell, Some(Cell::Date { .. })),
            B::RegExp => matches!(cell, Some(Cell::RegExp { .. })),
            B::NativeError => self.error_is_error(value) || matches!(cell, Some(Cell::Error(_))),
            B::Promise => self.is_promise(value),
            B::Map => self.heap.is_map(value),
            B::Set => self.heap.is_set(value),
            B::WeakMap => matches!(cell, Some(Cell::WeakMap { .. })),
            B::WeakSet => matches!(cell, Some(Cell::WeakSet { .. })),
            B::Proxy => matches!(cell, Some(Cell::Proxy { .. })),
            B::ArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { shared: false, .. })),
            B::SharedArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { shared: true, .. })),
            B::AnyArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { .. })),
            B::DataView => matches!(cell, Some(Cell::DataView { .. })),
            B::TypedArray => matches!(cell, Some(Cell::TypedArray { .. })),
            B::ArrayBufferView => {
                matches!(cell, Some(Cell::TypedArray { .. } | Cell::DataView { .. }))
            }
            B::ArgumentsObject => self
                .object_data(value)
                .is_some_and(Object::is_arguments_object),
            B::AsyncFunction | B::GeneratorFunction => match self.heap.function(value) {
                Some(FunctionRecord {
                    kind:
                        FunctionKind::User(program, function),
                    ..
                }) => self
                    .programs
                    .get(*program)
                    .and_then(|program| {
                        program.functions.get(*function as usize).map(|function| {
                            let header = function.header();
                            if brand == B::AsyncFunction {
                                header.is_async
                            } else {
                                header.is_generator
                            }
                        })
                    })
                    .unwrap_or(false),
                _ => false,
            },
            B::GeneratorObject => matches!(
                self.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::Generator | IteratorKind::AsyncGenerator,
                    ..
                })
            ),
            B::MapIterator => matches!(
                self.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::MapKeys
                        | IteratorKind::MapValues
                        | IteratorKind::MapEntries,
                    ..
                })
            ),
            B::SetIterator => matches!(
                self.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::SetValues | IteratorKind::SetEntries,
                    ..
                })
            ),
            B::ModuleNamespaceObject => {
                value.direct_object_index().is_some()
                    && self
                        .heap
                        .object(value)
                        .is_some_and(Object::is_module_namespace)
            }
            B::BooleanObject
            | B::NumberObject
            | B::StringObject
            | B::SymbolObject
            | B::BigIntObject
            | B::BoxedPrimitive => self
                .boxed_primitive_data(value)
                .is_some_and(|(actual, _)| brand == B::BoxedPrimitive || brand == actual),
            typed => {
                let kind = TYPED_BRANDS
                    .iter()
                    .find(|(brand, _)| *brand == typed)
                    .expect("typed brand")
                    .1;
                matches!(cell, Some(Cell::TypedArray { object, .. }) if object.native.kind() == kind)
            }
        })
    }

    pub(crate) fn embedding_proxy_target(&self, root: RootId) -> Result<Option<Value>, JsError> {
        Ok(self
            .embedding_proxy_details(root)?
            .map(|(target, _)| target))
    }

    pub(crate) fn embedding_proxy_details(
        &self,
        root: RootId,
    ) -> Result<Option<(Value, Value)>, JsError> {
        let value = self.embedding_value(root)?;
        Ok(match self.heap.get(value) {
            Some(Cell::Proxy {
                target, handler, ..
            }) => Some((*target, *handler)),
            _ => None,
        })
    }

    /// Read the same live slots and cursor used by normal collection iteration.
    pub(crate) fn embedding_collection_preview(
        &self,
        root: RootId,
    ) -> Result<Option<crate::CollectionPreview<Value>>, JsError> {
        use crate::CollectionPreview;
        let value = self.embedding_value(root)?;
        if let Some(record) = self.heap.collection(value) {
            return Ok(Some(match &record.entries {
                CollectionStorage::Map(entries) => CollectionPreview {
                    entries: entries.iter().flat_map(|(key, value)| [key, value]).collect(), is_key_value: true,
                },
                CollectionStorage::Set(entries) => CollectionPreview { entries: entries.to_vec(), is_key_value: false },
            }));
        }
        let preview = match (self.heap.iterator(value), self.heap.get(value)) {
            (_, Some(Cell::WeakMap { entries, .. })) => CollectionPreview {
                entries: entries.iter().flat_map(|&(key, value)| [key, value]).collect(), is_key_value: true,
            },
            (_, Some(Cell::WeakSet { entries, .. })) => CollectionPreview { entries: entries.to_vec(), is_key_value: false },
            (Some(IteratorRecord { source, kind, index, done, ext, .. }), _) => {
                let is_key_value = match kind {
                    IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::SetValues => {
                        false
                    }
                    IteratorKind::MapEntries | IteratorKind::SetEntries => true,
                    _ => return Ok(None),
                };
                let mut output = Vec::new();
                let mut position = ext.position(*index);
                if !*done {
                    if let Some(entries) = self.heap.map_entries(*source) {
                        while let Some((slot, (key, value))) = entries.next_live(position) {
                            match kind {
                                IteratorKind::MapKeys => output.push(key),
                                IteratorKind::MapValues => output.push(value),
                                IteratorKind::MapEntries => output.extend([key, value]),
                                _ => unreachable!("map iterator source"),
                            }
                            position = slot + 1;
                        }
                    } else if let Some(entries) = self.heap.set_entries(*source) {
                        while let Some((slot, value)) = entries.next_live(position) {
                            output.push(value);
                            if is_key_value {
                                output.push(value);
                            }
                            position = slot + 1;
                        }
                    }
                }
                CollectionPreview {
                    entries: output,
                    is_key_value,
                }
            }
            (_, _) => return Ok(None),
        };
        Ok(Some(preview))
    }

    pub(crate) fn embedding_builtin_data(
        &self,
        root: RootId,
    ) -> Result<Option<crate::BuiltinData<Value>>, JsError> {
        use crate::{BuiltinBrand as B, BuiltinData as D};
        let value = self.embedding_value(root)?;
        // Error branding is owned by object error data, including direct records.
        if self.error_is_error(value) {
            return Ok(Some(D::Error));
        }
        if self.is_promise(value) {
            return Ok(Some(D::Opaque));
        }
        if value.direct_object_index().is_some() {
            return Ok(self
                .boxed_primitive_data(value)
                .map(|(brand, value)| D::Primitive { brand, value }));
        }
        if let Some(entries) = self.heap.map_entries(value) {
            return Ok(Some(D::Map(entries.to_vec())));
        }
        if let Some(entries) = self.heap.set_entries(value) {
            return Ok(Some(D::Set(entries.to_vec())));
        }
        let data = match self.heap.get(value) {
            Some(Cell::Date { milliseconds, .. }) => D::Primitive {
                brand: B::Date,
                value: Value::number(*milliseconds),
            },
            Some(Cell::ArrayBuffer {
                bytes,
                shared,
                detached,
                ..
            }) => D::Bytes {
                brand: if *shared {
                    B::SharedArrayBuffer
                } else {
                    B::ArrayBuffer
                },
                bytes: if *detached {
                    Vec::new()
                } else {
                    bytes.to_vec()
                },
            },
            Some(Cell::TypedArray { object, .. }) => D::Bytes {
                brand: typed_array_brand(object.native.kind()),
                bytes: self.embedding_view_bytes(value).unwrap_or_default(),
            },
            Some(Cell::DataView { .. }) => D::Bytes {
                brand: B::DataView,
                bytes: self.embedding_view_bytes(value).unwrap_or_default(),
            },
            Some(Cell::RegExp { .. }) => D::RegExp,
            Some(Cell::WeakMap { .. } | Cell::WeakSet { .. }) => D::Opaque,
            Some(Cell::Error(_)) => D::Error,
            _ => return Ok(None),
        };
        Ok(Some(data))
    }

    pub(crate) fn embedding_floating_view_values(
        &mut self,
        root: RootId,
    ) -> Result<Option<Vec<f64>>, JsError> {
        let value = self.embedding_value(root)?;
        if !matches!(
            self.heap.get(value),
            Some(Cell::TypedArray { object, .. })
                if matches!(object.native.kind(), TypedArrayKind::Float16 | TypedArrayKind::Float32 | TypedArrayKind::Float64)
        ) {
            return Ok(None);
        }
        let length = self.typed_array_length(value).unwrap_or(0);
        Ok(Some(
            (0..length)
                .map(|index| {
                    self.typed_array_get(value, index)
                        .and_then(Value::as_number)
                        .unwrap_or(f64::NAN)
                })
                .collect(),
        ))
    }

    pub(crate) fn embedding_prevent_extensions(&mut self, object: RootId) -> Result<bool, JsError> {
        let object = self.embedding_value(object)?;
        let program = self.embedding_program()?;
        self.prevent_extensions(&program, object)
    }
}
