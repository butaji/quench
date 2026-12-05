//! The object, Reflect, JSON, Math, array, ArrayBuffer and TypedArray natives of
//! `Vm::call_native_table`.

use super::*;

impl Vm {
    /// Tries the object, array and buffer route groups in turn.
    pub(super) fn call_object_routes(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        self.call_object_prototype_route(p, native, this, args)
            .or_else(|| self.call_object_proto_accessor_native(p, native, this, args))
            .or_else(|| self.call_reflect_route(p, native, args))
            .or_else(|| self.call_json_global_native(p, native, args))
            .or_else(|| self.call_array_mutator_native(p, native, this, args))
            .or_else(|| self.call_array_query_native(p, native, this, args))
            .or_else(|| self.call_array_indexed_native(p, native, this, args))
            .or_else(|| self.call_array_modern_native(p, native, this, args))
            .or_else(|| self.call_array_iterator_native(p, native, this))
            .or_else(|| self.call_array_buffer_native(p, native, this, args))
            .or_else(|| self.call_array_buffer_accessor_native(p, native, this, args))
            .or_else(|| self.call_typed_array_native(p, native, this))
    }

    /// The `Object.prototype` methods.
    fn call_object_prototype_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ObjectPrototypeHasOwnProperty | Native::ObjectPrototypePropertyIsEnumerable => {
                Some(self.object_prototype_has_own(p, native, this, args))
            }
            Native::ObjectPrototypeLookupGetter | Native::ObjectPrototypeLookupSetter => {
                Some(self.object_prototype_lookup_accessor(p, native, this, args))
            }
            Native::ObjectPrototypeDefineGetter | Native::ObjectPrototypeDefineSetter => {
                Some(self.object_prototype_define_accessor(p, native, this, args))
            }
            Native::ObjectPrototypeToString => Some(self.object_prototype_to_string(p, this)),
            Native::ObjectPrototypeToLocaleString => {
                Some(self.object_prototype_to_locale_string(p, this))
            }
            Native::ObjectPrototypeValueOf => Some(self.box_object(this).map_err(|_| {
                self.type_error(
                    p,
                    "Object.prototype.valueOf called on null or undefined".into(),
                )
            })),
            Native::ObjectPrototypeIsPrototypeOf => {
                Some(self.object_prototype_is_prototype_of(p, this, args))
            }
            _ => None,
        }
    }

    /// The `__proto__` accessor of `Object.prototype`.
    fn call_object_proto_accessor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ObjectPrototypeProtoGetter => Some(self.object_prototype_proto_getter(p, this)),
            Native::ObjectPrototypeProtoSetter => {
                Some(self.object_prototype_proto_setter(p, this, args))
            }
            _ => None,
        }
    }

    /// `Object.prototype.hasOwnProperty` and `propertyIsEnumerable`: whether `this` owns the key,
    /// enumerable for the second.
    fn object_prototype_has_own(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let key_value =
            self.to_property_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let receiver = self.box_object_or_type_error(p, this)?;
        let found = match self.own_property_enumerable(p, receiver, key_value)? {
            Some(enumerable) => native == Native::ObjectPrototypeHasOwnProperty || enumerable,
            None => false,
        };
        Ok(if found { Value::TRUE } else { Value::FALSE })
    }

    /// `__lookupGetter__` and `__lookupSetter__`: the accessor of the key on `this` or the first
    /// prototype that owns it.
    fn object_prototype_lookup_accessor(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let key = self.to_property_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let mut object = self.box_object(this)?;
        loop {
            let descriptor = self.object_get_own_property_descriptor(p, &[object, key])?;
            if !descriptor.is_undefined() {
                let field = self.intern_atom(if native == Native::ObjectPrototypeLookupGetter {
                    "get"
                } else {
                    "set"
                });
                return self.get_property(p, descriptor, field);
            }
            object = self.object_get_prototype_of(p, object)?;
            if object.is_null() {
                return Ok(Value::UNDEFINED);
            }
        }
    }

    /// `Object.prototype.isPrototypeOf`: whether `this` is on the prototype chain of `args[0]`.
    fn object_prototype_is_prototype_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.object_data(target).is_none() {
            return Ok(Value::FALSE);
        }
        let prototype = self.box_object(this)?;
        let mut current = target;
        let mut found = false;
        while self.is_object_like(current) {
            current = self.object_get_prototype_of(p, current)?;
            if current == prototype {
                found = true;
                break;
            }
            if current.is_null() {
                break;
            }
        }
        Ok(if found { Value::TRUE } else { Value::FALSE })
    }

    /// The `__proto__` getter: the prototype of `this`.
    fn object_prototype_proto_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let object = self.box_object(this)?;
        self.object_get_prototype_of(p, object)
    }

    /// The `__proto__` setter: sets the prototype of `this` to `args[0]` when that is an object
    /// or null, and does nothing else.
    fn object_prototype_proto_setter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let proto = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.is_object_like(this) && (proto.is_null() || self.object_data(proto).is_some()) {
            self.object_set_prototype_of(p, this, proto)?;
        }
        Ok(Value::UNDEFINED)
    }

    /// The Reflect functions and the internal methods the object-literal and `super` natives run.
    fn call_reflect_route(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ReflectGet
            | Native::ReflectHas
            | Native::ReflectApply
            | Native::ReflectGetOwnPropertyDescriptor
            | Native::ReflectDefineProperty
            | Native::ReflectDeleteProperty
            | Native::ReflectPreventExtensions
            | Native::ReflectIsExtensible
            | Native::ReflectSet
            | Native::SuperSet
            | Native::ObjectLiteralPrototype
            | Native::ObjectLiteralCreate
            | Native::ReflectOwnKeys
            | Native::ReflectGetPrototypeOf
            | Native::ReflectSetPrototypeOf
            | Native::ReflectConstruct => Some(self.call_reflect_native(p, native, args)),
            _ => None,
        }
    }

    /// The JSON functions, `isNaN`, `isFinite`, `Math.log` and `Math.pow`.
    fn call_json_global_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::JsonParse => Some(self.json_parse(p, args)),
            Native::JsonStringify => Some(self.json_stringify(p, args)),
            Native::JsonRawJson => Some(self.json_raw_json(p, args)),
            Native::JsonIsRawJson => Some(self.json_is_raw_json(args)),
            Native::GlobalIsNaN | Native::GlobalIsFinite => {
                Some(self.global_number_predicate_native(p, native, args))
            }
            Native::MathLog | Native::MathPow => Some(self.math_binary_native(p, native, args)),
            _ => None,
        }
    }

    /// `isNaN` and `isFinite`: the predicate of the argument's number, converted first.
    fn global_number_predicate_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let number = self.to_number(p, value)?;
        Ok(Value::boolean(
            crate::vm::number::global_number_predicate(native, number).unwrap_or_default(),
        ))
    }

    /// `Math.log` and `Math.pow`: each argument converted in order, then the one numeric body
    /// (`number::math_numbers`).
    fn math_binary_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let a = args.first().copied().unwrap_or(Value::UNDEFINED);
        let x = self.to_number(p, a)?;
        let y = if native == Native::MathPow {
            self.to_number(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?
        } else {
            f64::NAN
        };
        let result = crate::vm::number::math_numbers(native, &[x, y])
            .or_else(|| crate::vm::number::math_unary(native, x));
        Ok(Value::number(result.unwrap_or(f64::NAN)))
    }

    /// The array methods that change their receiver.
    fn call_array_mutator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArrayPush => Some(self.array_push_native(p, this, args)),
            Native::ArrayPop => Some(self.array_pop_native(p, this)),
            Native::ArrayReverse => Some(self.array_reverse_native(p, this)),
            Native::ArrayShift => Some(self.array_shift_native(p, this)),
            Native::ArrayUnshift => Some(self.array_unshift_native(p, this, args)),
            Native::ArraySplice => Some(self.array_splice_native(p, this, args)),
            Native::ArrayFill => Some(self.array_fill_native(p, this, args)),
            _ => None,
        }
    }

    /// The array methods that read their receiver, and `Array.isArray`.
    fn call_array_query_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArraySlice => Some(self.array_slice_native(p, this, args)),
            Native::ArrayIncludes => Some(self.array_includes_native(p, this, args)),
            Native::ArrayJoin => Some(self.array_join_native(p, this, args)),
            Native::ArrayConcat => Some(self.array_concat_native(p, this, args)),
            Native::ArrayFlat => Some(self.array_flatten_native(p, native, this, args)),
            Native::ArrayIsArray => Some(self.array_is_array_native(p, args)),
            _ => None,
        }
    }

    /// `Array.isArray`: whether `args[0]` is an array.
    fn array_is_array_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        Ok(if self.is_array(p, value)? {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    /// The array methods that call a callback for each index.
    fn call_array_indexed_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArrayAt
            | Native::ArrayLastIndexOf
            | Native::ArrayIndexOf
            | Native::ArrayCopyWithin
            | Native::ArrayWith
            | Native::ArrayForEach
            | Native::ArrayMap
            | Native::ArrayFilter
            | Native::ArraySome
            | Native::ArrayEvery
            | Native::ArrayFind
            | Native::ArrayFindIndex
            | Native::ArrayFindLast
            | Native::ArrayFindLastIndex
            | Native::ArrayGroup
            | Native::ArrayGroupToMap
            | Native::ArrayFlatMap
            | Native::ArrayReduce
            | Native::ArrayReduceRight => Some(self.array_indexed_native(p, native, this, args)),
            _ => None,
        }
    }

    /// The copying array methods, `Array.from` and `Array.of`, and the TypedArray statics.
    fn call_array_modern_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArrayToReversed
            | Native::ArrayToSpliced
            | Native::ArraySort
            | Native::ArrayToSorted
            | Native::ArrayToString
            | Native::ArrayToLocaleString
            | Native::ArraySpecies
            | Native::ArrayFrom
            | Native::ArrayFromAsync
            | Native::ArrayOf
            | Native::TypedArrayFrom
            | Native::TypedArrayOf => Some(self.array_modern_native(p, native, this, args)),
            _ => None,
        }
    }

    /// The array and string iterators.
    fn call_array_iterator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Routed {
        match native {
            Native::ArrayKeys | Native::ArrayValues | Native::ArrayEntries => {
                Some(self.array_iterator_native(p, native, this))
            }
            Native::StringValues => Some(self.string_iterator_native(p, this)),
            _ => None,
        }
    }

    /// The `ArrayBuffer` and `SharedArrayBuffer` slices, transfers and resize.
    fn call_array_buffer_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArrayBufferSlice => Some(self.array_buffer_slice_native(p, this, args, false)),
            Native::SharedArrayBufferSlice => {
                Some(self.array_buffer_slice_native(p, this, args, true))
            }
            Native::ArrayBufferTransfer => {
                Some(self.array_buffer_transfer_native(p, this, args, true, false))
            }
            Native::ArrayBufferResize => Some(self.array_buffer_resize_native(p, this, args)),
            Native::ArrayBufferTransferToFixedLength => {
                Some(self.array_buffer_transfer_native(p, this, args, false, false))
            }
            Native::ArrayBufferTransferToImmutable => {
                Some(self.array_buffer_transfer_native(p, this, args, false, true))
            }
            Native::ArrayBufferSliceToImmutable => {
                Some(self.array_buffer_slice_immutable_native(p, this, args))
            }
            _ => None,
        }
    }

    /// The `ArrayBuffer` getters, detach and grow, and the `ArrayBuffer` species getter.
    fn call_array_buffer_accessor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::ArrayBufferByteLengthGetter
            | Native::ArrayBufferDetachedGetter
            | Native::ArrayBufferImmutableGetter
            | Native::ArrayBufferMaxByteLengthGetter
            | Native::ArrayBufferResizableGetter
            | Native::SharedArrayBufferByteLengthGetter
            | Native::SharedArrayBufferGrowableGetter
            | Native::SharedArrayBufferMaxByteLengthGetter => {
                Some(self.array_buffer_getter_native(p, native, this))
            }
            Native::DetachArrayBuffer => Some(self.detach_array_buffer_native(p, args)),
            Native::SharedArrayBufferGrow => {
                Some(self.shared_array_buffer_grow_native(p, this, args))
            }
            Native::ArrayBufferSpecies => Some(Ok(this)),
            _ => None,
        }
    }

    /// The TypedArray `@@toStringTag` and the buffer, length and offset getters.
    fn call_typed_array_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Routed {
        match native {
            Native::TypedArrayToStringTag => Some(Ok(self.typed_array_to_string_tag_native(this))),
            Native::TypedArrayBufferGetter
            | Native::TypedArrayByteLengthGetter
            | Native::TypedArrayByteOffsetGetter
            | Native::TypedArrayLengthGetter => {
                Some(self.typed_array_getter_native(p, native, this))
            }
            _ => None,
        }
    }
}
