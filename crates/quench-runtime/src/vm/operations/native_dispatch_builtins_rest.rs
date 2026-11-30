use super::*;

impl Vm {
    pub(super) fn call_native_reflect(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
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
            | Native::ReflectConstruct => self.call_reflect_native(p, native, args),
            Native::JsonParse => self.json_parse(p, args),
            Native::JsonStringify => self.json_stringify(p, args),
            Native::JsonRawJson => self.json_raw_json(p, args),
            Native::JsonIsRawJson => self.json_is_raw_json(args),
            Native::GlobalIsNaN | Native::GlobalIsFinite => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                let number = self.to_number(p, value)?;
                Ok(Value::boolean(super::super::number::global_number_predicate(native, number).unwrap_or_default()))
            }
            _ => self.call_native_math_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_math_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            // Each argument converted in order, then the one numeric body (`number::math_numbers`).
            Native::MathLog | Native::MathPow => {
                let a = args.first().copied().unwrap_or(Value::UNDEFINED);
                let x = self.to_number(p, a)?;
                let y = if native == Native::MathPow {
                    self.to_number(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?
                } else {
                    f64::NAN
                };
                let result = super::super::number::math_numbers(native, &[x, y]).or_else(|| super::super::number::math_unary(native, x));
                Ok(Value::number(result.unwrap_or(f64::NAN)))
            }
            Native::ArrayPush => self.array_push_native(p, this, args),
            Native::ArrayIsArray => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                Ok(if self.is_array(p, value)? {
                    Value::TRUE
                } else {
                    Value::FALSE
                })
            }
            Native::ArrayPop => self.array_pop_native(p, this),
            Native::ArraySlice => self.array_slice_native(p, this, args),
            Native::ArrayIncludes => self.array_includes_native(p, this, args),
            _ => self.call_native_array_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_array_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayJoin => self.array_join_native(p, this, args),
            Native::ArrayConcat => self.array_concat_native(p, this, args),
            Native::ArrayFlat => self.array_flatten_native(p, native, this, args),
            Native::ArrayReverse => self.array_reverse_native(p, this),
            Native::ArrayShift => self.array_shift_native(p, this),
            Native::ArrayUnshift => self.array_unshift_native(p, this, args),
            Native::ArraySplice => self.array_splice_native(p, this, args),
            Native::ArrayFill => self.array_fill_native(p, this, args),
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
            | Native::ArrayReduceRight => self.array_indexed_native(p, native, this, args),
            _ => self.call_native_array_3(p, native, this, args),
        }
    }

    pub(super) fn call_native_array_3(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayToReversed
            | Native::ArrayToSpliced
            | Native::ArraySort
            | Native::ArrayToSorted
            | Native::ArrayToString
            | Native::ArrayToLocaleString
            | Native::ArraySpecies => self.array_modern_native(p, native, this, args),
            Native::ArrayKeys | Native::ArrayValues | Native::ArrayEntries => {
                self.array_iterator_native(p, native, this)
            }
            Native::StringValues => self.string_iterator_native(p, this),
            Native::ArrayBufferSlice => self.array_buffer_slice_native(p, this, args, false),
            Native::SharedArrayBufferSlice => self.array_buffer_slice_native(p, this, args, true),
            Native::ArrayBufferTransfer => {
                self.array_buffer_transfer_native(p, this, args, true, false)
            }
            Native::ArrayBufferResize => self.array_buffer_resize_native(p, this, args),
            Native::ArrayBufferTransferToFixedLength => {
                self.array_buffer_transfer_native(p, this, args, false, false)
            }
            Native::ArrayBufferTransferToImmutable => {
                self.array_buffer_transfer_native(p, this, args, false, true)
            }
            _ => self.call_native_array_4(p, native, this, args),
        }
    }

    pub(super) fn call_native_array_4(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayBufferSliceToImmutable => {
                self.array_buffer_slice_immutable_native(p, this, args)
            }
            Native::ArrayBufferByteLengthGetter
            | Native::ArrayBufferDetachedGetter
            | Native::ArrayBufferImmutableGetter
            | Native::ArrayBufferMaxByteLengthGetter
            | Native::ArrayBufferResizableGetter
            | Native::SharedArrayBufferByteLengthGetter
            | Native::SharedArrayBufferGrowableGetter
            | Native::SharedArrayBufferMaxByteLengthGetter => {
                self.array_buffer_getter_native(p, native, this)
            }
            Native::DetachArrayBuffer => self.detach_array_buffer_native(p, args),
            Native::SharedArrayBufferGrow => self.shared_array_buffer_grow_native(p, this, args),
            Native::ArrayFrom
            | Native::ArrayFromAsync
            | Native::ArrayOf
            | Native::TypedArrayFrom
            | Native::TypedArrayOf => self.array_modern_native(p, native, this, args),
            Native::TypedArrayToStringTag => Ok(self.typed_array_to_string_tag_native(this)),
            Native::TypedArrayBufferGetter
            | Native::TypedArrayByteLengthGetter
            | Native::TypedArrayByteOffsetGetter
            | Native::TypedArrayLengthGetter => self.typed_array_getter_native(p, native, this),
            Native::FunctionPrototype => Ok(Value::UNDEFINED),
            _ => self.call_native_function_1(p, native, this, args),
        }
    }

    pub(super) fn call_native_function_1(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::FunctionPrototypeHasInstance => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                Ok(if self.ordinary_has_instance(p, this, value)? {
                    Value::TRUE
                } else {
                    Value::FALSE
                })
            }
            Native::FunctionCall => {
                let receiver = args.first().copied().unwrap_or(Value::UNDEFINED);
                self.call_value(p, this, receiver, args.get(1..).unwrap_or_default())
            }
            Native::FunctionApply => {
                let receiver = args.first().copied().unwrap_or(Value::UNDEFINED);
                let argument_array = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let arguments = self.call_argument_list(p, argument_array, true)?;
                self.call_value(p, this, receiver, &arguments)
            }
            Native::FunctionBind => self.bind_function(p, this, args),
            Native::FunctionBoundCall => self.call_bound_function(p, args),
            _ => self.call_native_function_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_function_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::FunctionToString => {
                if !self.is_function(this) {
                    return Err(self.type_error(
                        p,
                        "Function.prototype.toString called on incompatible receiver".into(),
                    ));
                }
                if let Some(source) = self.function_source_value(this) {
                    return Ok(source);
                }
                Ok(self
                    .heap
                    .alloc_string("function () { [native code] }".into()))
            }
            Native::Number
            | Native::NumberIsNaN
            | Native::NumberIsFinite
            | Native::NumberIsInteger
            | Native::NumberIsSafeInteger => self.call_number_native(p, native, args),
            Native::NumberFixed => self.number_format(p, this, args, native),
            Native::NumberPrecision => self.number_format(p, this, args, native),
            _ => self.call_native_string(p, native, this, args),
        }
    }

    pub(super) fn call_native_string(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::String => {
                let argument = self.string_constructor_argument(args);
                let text = if let Some(description) = self.heap.symbol_data(argument) {
                    JsString::from(format!("Symbol({})", description.as_deref().unwrap_or("")))
                } else {
                    self.coerce_js_string(p, argument)?
                };
                Ok(self.heap.alloc_string(text))
            }
            Native::Symbol => self.call_symbol_constructor(p, args),
            Native::SymbolToString
            | Native::SymbolToPrimitive
            | Native::SymbolValueOf
            | Native::SymbolDescriptionGetter => self.call_symbol_value_native(p, native, this),
            Native::SymbolFor | Native::SymbolKeyFor => self.call_symbol_native(p, native, args),
            Native::TemporalPlainMonthDayToString
            | Native::TemporalPlainMonthDayToJSON
            | Native::TemporalPlainMonthDayToLocaleString
            | Native::TemporalPlainYearMonthToString
            | Native::TemporalPlainYearMonthToJSON
            | Native::TemporalPlainYearMonthToLocaleString => {
                layer_hooks::intl_temporal_call(self, p, native, this, args)
            }
            _ => self.call_native_object_4(p, native, this, args),
        }
    }

    pub(super) fn call_native_object_4(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::Object
            | Native::Array
            | Native::Map
            | Native::Set
            | Native::WeakMap
            | Native::WeakSet
            | Native::WeakRef
            | Native::DisposableStack
            | Native::AsyncDisposableStack => self.construct_native(p, native, args),
            Native::RegExp => self.construct_regexp_native(p, args, None),
            Native::ThrowTypeError => {
                Err(self.type_error(p, "restricted arguments property".into()))
            }
            Native::FinalizationRegistry => {
                Err(self.type_error(p, "Constructor FinalizationRegistry requires 'new'".into()))
            }
            Native::FunctionCaller => {
                if self.function_caller_is_restricted(this) {
                    Err(self.type_error(p, "restricted function caller access".into()))
                } else {
                    self.function_caller_value(this)
                }
            }
            Native::CallSiteConstructor => self.call_site_constructor(p),
            Native::ErrorToString => self.error_to_string(p, this),
            Native::ErrorCaptureStackTrace => self.error_capture_stack_trace(p, args),
            _ => self.call_native_error(p, native, this, args),
        }
    }

    pub(super) fn call_native_error(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ErrorIsError => Ok(
                if self.error_is_error(args.first().copied().unwrap_or(Value::UNDEFINED)) {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            ),
            Native::ErrorStackGetter => self.error_stack_getter(p, this),
            Native::ErrorStackSetter => self.error_stack_setter(p, this, args),
            Native::CallSiteGetFileName
            | Native::CallSiteGetThis
            | Native::CallSiteGetFunction
            | Native::CallSiteGetFunctionName
            | Native::CallSiteGetLineNumber
            | Native::CallSiteGetColumnNumber
            | Native::CallSiteGetTypeName
            | Native::CallSiteGetMethodName
            | Native::CallSiteIsEval
            | Native::CallSiteGetEvalOrigin
            | Native::CallSiteIsConstructor
            | Native::CallSiteIsNative
            | Native::CallSiteToString => self.call_site_native(p, native, this),
            Native::ArrayBufferSpecies => Ok(this),
            Native::NumberExponential => self.number_exponential(p, this, args),
            _ => self.call_native_other(p, native, this, args),
        }
    }

    pub(super) fn call_native_other(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            native if native.is_error_constructor() => {
                let callee = self
                    .active_native_callable()
                    .unwrap_or_else(|| self.native_value(native));
                self.construct_value_with_new_target(p, callee, callee, args)
            }
            // Last among the guarded arms, so the named natives above dispatch by one jump.
            native if native.is_host_control_native() => self.call_host(p, native, args),
            _ => self.call_primitive_native(p, native, this, args),
        }
    }
}
