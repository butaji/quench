//! embedding API: object introspection.

use super::*;

impl Vm {
    pub(crate) fn embedding_heap_memory_composition(&self) -> crate::HeapMemoryComposition {
        self.core.heap.memory_composition()
    }

    pub(crate) fn embedding_objects_with_prototype(&self, prototype: Value) -> Vec<Value> {
        self.core.heap.objects_with_prototype(prototype)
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
        let brand = match self.core.heap.get(payload) {
            _ if self.core.heap.is_string(payload) => B::StringObject,
            _ if self.core.heap.is_symbol(payload) => B::SymbolObject,
            Some(Cell::BigInt(_)) => B::BigIntObject,
            _ if payload.as_bool().is_some() => B::BooleanObject,
            _ if payload.as_number().is_some() => B::NumberObject,
            _ => unreachable!("primitive wrapper contains primitive data"),
        };
        Some((brand, payload))
    }

    #[quench_macros::test_visible]
    pub(crate) fn embedding_host_weak_root(&mut self, target: RootId) -> Result<RootId, JsError> {
        let value = self.embedding_value(target)?;
        let target = self
            .heap
            .weak_handle(value)
            .ok_or_else(|| JsError("host weak reference requires a live heap value".into()))?;
        // The existing WeakRef cell owns target pruning before slot reuse. This
        // private cell has no guest prototype and never adds a kept object.
        let reference = self.core.heap.alloc(Cell::WeakRef {
            object: Box::new(Self::empty_object(Value::NULL)),
            target: Some(target),
        });
        Ok(self.core.heap.root(reference))
    }

    pub(crate) fn embedding_collection_epoch(&self) -> u64 {
        self.core.heap.collection_epoch()
    }

    #[quench_macros::test_visible]
    pub(crate) fn embedding_host_weak_value(&self, reference: RootId) -> Option<Value> {
        self.core.heap.weak_reference_value(reference)
    }

    pub(crate) fn embedding_weak_map_get(
        &self,
        map: RootId,
        key: RootId,
    ) -> Result<Value, JsError> {
        let map = self.embedding_value(map)?;
        let key = self.embedding_value(key)?;
        let Some(Cell::WeakMap { entries, .. }) = self.core.heap.get(map) else {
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
        let cell = self.core.heap.get(value);
        Ok(match brand {
            B::External | B::Date | B::RegExp | B::NativeError | B::Promise | B::Map | B::Set => {
                self.heap_brand_matches(value, cell, brand)
            }
            B::WeakMap
            | B::WeakSet
            | B::Proxy
            | B::ArrayBuffer
            | B::SharedArrayBuffer
            | B::AnyArrayBuffer => weak_or_buffer_brand_matches(cell, brand),
            B::DataView | B::TypedArray | B::ArrayBufferView => view_brand_matches(cell, brand),
            B::ArgumentsObject
            | B::ModuleNamespaceObject
            | B::BooleanObject
            | B::NumberObject
            | B::StringObject
            | B::SymbolObject
            | B::BigIntObject
            | B::BoxedPrimitive => self.value_brand_matches(value, brand),
            B::AsyncFunction | B::GeneratorFunction => self.function_brand_matches(value, brand),
            B::GeneratorObject | B::MapIterator | B::SetIterator => {
                self.iterator_brand_matches(value, brand)
            }
            typed => typed_brand_matches(cell, typed),
        })
    }

    /// Whether `value` carries one of the object-level brands `embedding_has_builtin_brand` routes here.
    fn heap_brand_matches(
        &self,
        value: Value,
        cell: Option<&Cell>,
        brand: crate::BuiltinBrand,
    ) -> bool {
        use crate::BuiltinBrand as B;
        match brand {
            B::External => self
                .heap
                .object(value)
                .and_then(Object::external_address)
                .is_some(),
            B::Date => matches!(cell, Some(Cell::Date { .. })),
            B::RegExp => matches!(cell, Some(Cell::RegExp { .. })),
            B::NativeError => self.error_is_error(value) || matches!(cell, Some(Cell::Error(_))),
            B::Promise => self.is_promise(value),
            B::Map => self.core.heap.is_map(value),
            B::Set => self.core.heap.is_set(value),
            _ => false,
        }
    }

    /// Whether `value` is an arguments object or a module namespace, or a boxed primitive of the brand.
    fn value_brand_matches(&self, value: Value, brand: crate::BuiltinBrand) -> bool {
        use crate::BuiltinBrand as B;
        match brand {
            B::ArgumentsObject => self
                .object_data(value)
                .is_some_and(Object::is_arguments_object),
            B::ModuleNamespaceObject => {
                value.direct_object_index().is_some()
                    && self
                        .heap
                        .object(value)
                        .is_some_and(Object::is_module_namespace)
            }
            _ => self
                .boxed_primitive_data(value)
                .is_some_and(|(actual, _)| brand == B::BoxedPrimitive || brand == actual),
        }
    }

    /// Whether `value` is an async or generator function, by its header.
    fn function_brand_matches(&self, value: Value, brand: crate::BuiltinBrand) -> bool {
        use crate::BuiltinBrand as B;
        match self.core.heap.function(value) {
            Some(FunctionRecord {
                kind: FunctionKind::User(program, function),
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
        }
    }

    /// Whether `value` is a generator object or a Map, Set, or their iterators.
    fn iterator_brand_matches(&self, value: Value, brand: crate::BuiltinBrand) -> bool {
        use crate::BuiltinBrand as B;
        match brand {
            B::GeneratorObject => matches!(
                self.core.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::Generator | IteratorKind::AsyncGenerator,
                    ..
                })
            ),
            B::MapIterator => matches!(
                self.core.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::MapKeys
                        | IteratorKind::MapValues
                        | IteratorKind::MapEntries,
                    ..
                })
            ),
            B::SetIterator => matches!(
                self.core.heap.iterator(value),
                Some(IteratorRecord {
                    kind: IteratorKind::SetValues | IteratorKind::SetEntries,
                    ..
                })
            ),
            _ => false,
        }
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
        Ok(match self.core.heap.get(value) {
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
        if let Some(record) = self.core.heap.collection(value) {
            return Ok(Some(match &record.entries {
                CollectionStorage::Map(entries) => CollectionPreview {
                    entries: entries
                        .iter()
                        .flat_map(|(key, value)| [key, value])
                        .collect(),
                    is_key_value: true,
                },
                CollectionStorage::Set(entries) => CollectionPreview {
                    entries: entries.to_vec(),
                    is_key_value: false,
                },
            }));
        }
        let Some(preview) = self.weak_or_iterator_preview(value) else {
            return Ok(None);
        };
        Ok(Some(preview))
    }

    /// The preview of a weak collection or a live iterator `value`, or `None` for any other value.
    fn weak_or_iterator_preview(&self, value: Value) -> Option<crate::CollectionPreview<Value>> {
        use crate::CollectionPreview;
        match (self.core.heap.iterator(value), self.core.heap.get(value)) {
            (_, Some(Cell::WeakMap { entries, .. })) => Some(CollectionPreview {
                entries: entries
                    .iter()
                    .flat_map(|&(key, value)| [key, value])
                    .collect(),
                is_key_value: true,
            }),
            (_, Some(Cell::WeakSet { entries, .. })) => Some(CollectionPreview {
                entries: entries.to_vec(),
                is_key_value: false,
            }),
            (Some(record), _) => self.live_iterator_preview(record),
            (_, _) => None,
        }
    }

    /// The live remaining entries of a Map or Set iterator, for `embedding_collection_preview`.
    /// `None` for an iterator kind that yields no entries of a collection.
    fn live_iterator_preview(
        &self,
        record: &IteratorRecord,
    ) -> Option<crate::CollectionPreview<Value>> {
        let IteratorRecord {
            source,
            kind,
            index,
            done,
            ext,
            ..
        } = record;
        let is_key_value = match kind {
            IteratorKind::MapKeys | IteratorKind::MapValues | IteratorKind::SetValues => false,
            IteratorKind::MapEntries | IteratorKind::SetEntries => true,
            _ => return None,
        };
        let mut output = Vec::new();
        let mut position = ext.position(*index);
        if !*done {
            self.push_live_iterator_entries(
                *source,
                kind,
                is_key_value,
                &mut position,
                &mut output,
            );
        }
        Some(crate::CollectionPreview {
            entries: output,
            is_key_value,
        })
    }

    /// Appends the entries a Map or Set iterator has not yet visited, advancing `position` past them.
    fn push_live_iterator_entries(
        &self,
        source: Value,
        kind: &IteratorKind,
        is_key_value: bool,
        position: &mut usize,
        output: &mut Vec<Value>,
    ) {
        if let Some(entries) = self.core.heap.map_entries(source) {
            while let Some((slot, (key, value))) = entries.next_live(*position) {
                match kind {
                    IteratorKind::MapKeys => output.push(key),
                    IteratorKind::MapValues => output.push(value),
                    IteratorKind::MapEntries => output.extend([key, value]),
                    _ => unreachable!("map iterator source"),
                }
                *position = slot + 1;
            }
        } else if let Some(entries) = self.core.heap.set_entries(source) {
            while let Some((slot, value)) = entries.next_live(*position) {
                output.push(value);
                if is_key_value {
                    output.push(value);
                }
                *position = slot + 1;
            }
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn embedding_builtin_data(
        &self,
        root: RootId,
    ) -> Result<Option<crate::BuiltinData<Value>>, JsError> {
        use crate::BuiltinData as D;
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
        if let Some(entries) = self.core.heap.map_entries(value) {
            return Ok(Some(D::Map(entries.to_vec())));
        }
        if let Some(entries) = self.core.heap.set_entries(value) {
            return Ok(Some(D::Set(entries.to_vec())));
        }
        Ok(self.cell_builtin_data(value))
    }

    /// The builtin data of a heap cell that is not an error, a promise, a primitive or a collection.
    fn cell_builtin_data(&self, value: Value) -> Option<crate::BuiltinData<Value>> {
        use crate::{BuiltinBrand as B, BuiltinData as D};
        match self.core.heap.get(value) {
            Some(Cell::Date { milliseconds, .. }) => Some(D::Primitive {
                brand: B::Date,
                value: Value::number(*milliseconds),
            }),
            Some(Cell::ArrayBuffer {
                bytes,
                shared,
                detached,
                ..
            }) => Some(D::Bytes {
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
            }),
            Some(Cell::TypedArray { .. } | Cell::DataView { .. }) => self.view_builtin_data(value),
            Some(Cell::RegExp { .. }) => Some(D::RegExp),
            Some(Cell::WeakMap { .. } | Cell::WeakSet { .. }) => Some(D::Opaque),
            Some(Cell::Error(_)) => Some(D::Error),
            _ => None,
        }
    }

    /// The bytes of a typed array or DataView, branded by its element kind.
    fn view_builtin_data(&self, value: Value) -> Option<crate::BuiltinData<Value>> {
        use crate::{BuiltinBrand as B, BuiltinData as D};
        match self.core.heap.get(value) {
            Some(Cell::TypedArray { object, .. }) => Some(D::Bytes {
                brand: typed_array_brand(object.native.kind()),
                bytes: self.embedding_view_bytes(value).unwrap_or_default(),
            }),
            Some(Cell::DataView { .. }) => Some(D::Bytes {
                brand: B::DataView,
                bytes: self.embedding_view_bytes(value).unwrap_or_default(),
            }),
            _ => None,
        }
    }

    pub(crate) fn embedding_floating_view_values(
        &mut self,
        root: RootId,
    ) -> Result<Option<Vec<f64>>, JsError> {
        let value = self.embedding_value(root)?;
        if !matches!(
            self.core.heap.get(value),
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

/// Whether a weak collection, proxy, or array buffer cell carries the brand.
fn weak_or_buffer_brand_matches(cell: Option<&Cell>, brand: crate::BuiltinBrand) -> bool {
    use crate::BuiltinBrand as B;
    match brand {
        B::WeakMap => matches!(cell, Some(Cell::WeakMap { .. })),
        B::WeakSet => matches!(cell, Some(Cell::WeakSet { .. })),
        B::Proxy => matches!(cell, Some(Cell::Proxy { .. })),
        B::ArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { shared: false, .. })),
        B::SharedArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { shared: true, .. })),
        B::AnyArrayBuffer => matches!(cell, Some(Cell::ArrayBuffer { .. })),
        _ => false,
    }
}

/// Whether a view cell carries the brand: a DataView, a typed array, or either as an ArrayBufferView.
fn view_brand_matches(cell: Option<&Cell>, brand: crate::BuiltinBrand) -> bool {
    use crate::BuiltinBrand as B;
    match brand {
        B::DataView => matches!(cell, Some(Cell::DataView { .. })),
        B::TypedArray => matches!(cell, Some(Cell::TypedArray { .. })),
        B::ArrayBufferView => cell.is_some_and(Cell::is_buffer_view),
        _ => false,
    }
}

/// Whether a typed array cell is of the element kind the typed brand names.
fn typed_brand_matches(cell: Option<&Cell>, typed: crate::BuiltinBrand) -> bool {
    let kind = TYPED_BRANDS
        .iter()
        .find(|(brand, _)| *brand == typed)
        .expect("typed brand")
        .1;
    matches!(cell, Some(Cell::TypedArray { object, .. }) if object.native.kind() == kind)
}
