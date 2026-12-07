//! The Function, Number, Symbol, constructor, error and call-site natives of
//! `Vm::call_native_table`.

use super::*;

impl Vm {
    /// Tries the function, number, constructor and error route groups in turn.
    pub(super) fn call_function_routes(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        self.call_function_native(p, native, this, args)
            .or_else(|| self.call_number_symbol_native(p, native, this, args))
            .or_else(|| self.call_constructor_native(p, native, args))
            .or_else(|| self.call_error_native(p, native, this, args))
            .or_else(|| self.call_call_site_native(p, native, this))
    }

    /// The `Function.prototype` methods, and `Function.prototype.caller`'s restricted getter.
    fn call_function_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::FunctionPrototype => Some(Ok(Value::UNDEFINED)),
            Native::FunctionPrototypeHasInstance => {
                Some(self.function_prototype_has_instance(p, this, args))
            }
            Native::FunctionCall => {
                let receiver = args.first().copied().unwrap_or(Value::UNDEFINED);
                Some(self.call_value(p, this, receiver, args.get(1..).unwrap_or_default()))
            }
            Native::FunctionApply => Some(self.function_prototype_apply(p, this, args)),
            Native::FunctionBind => Some(self.bind_function(p, this, args)),
            Native::FunctionBoundCall => Some(self.call_bound_function(p, args)),
            Native::FunctionToString => Some(self.function_prototype_to_string(p, this)),
            Native::FunctionCaller => Some(if self.function_caller_is_restricted(this) {
                Err(self.type_error(p, "restricted function caller access".into()))
            } else {
                self.function_caller_value(this)
            }),
            _ => None,
        }
    }

    /// `Function.prototype[Symbol.hasInstance]`: the ordinary `instanceof` test of `args[0]`.
    fn function_prototype_has_instance(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        Ok(if self.ordinary_has_instance(p, this, value)? {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    /// `Function.prototype.apply`: calls `this` with `args[0]` and the list `args[1]` makes.
    fn function_prototype_apply(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let receiver = args.first().copied().unwrap_or(Value::UNDEFINED);
        let argument_array = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let arguments = self.call_argument_list(p, argument_array, true)?;
        self.call_value(p, this, receiver, &arguments)
    }

    /// `Function.prototype.toString`: a function's own source text, else its native-code text.
    fn function_prototype_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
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

    /// The `Number` functions, the number formats, `Symbol` and its prototype and statics.
    fn call_number_symbol_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::Number
            | Native::NumberIsNaN
            | Native::NumberIsFinite
            | Native::NumberIsInteger
            | Native::NumberIsSafeInteger => Some(self.call_number_native(p, native, args)),
            Native::NumberFixed | Native::NumberPrecision => {
                Some(self.number_format(p, this, args, native))
            }
            Native::NumberExponential => Some(self.number_exponential(p, this, args)),
            Native::Symbol => Some(self.call_symbol_constructor(p, args)),
            Native::SymbolToString
            | Native::SymbolToPrimitive
            | Native::SymbolValueOf
            | Native::SymbolDescriptionGetter => {
                Some(self.call_symbol_value_native(p, native, this))
            }
            Native::SymbolFor | Native::SymbolKeyFor => {
                Some(self.call_symbol_native(p, native, args))
            }
            _ => None,
        }
    }

    /// The built-in constructors that construct from `new` and the `RegExp` and `throw` ones.
    fn call_constructor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::Object
            | Native::Array
            | Native::Map
            | Native::Set
            | Native::WeakMap
            | Native::WeakSet
            | Native::WeakRef
            | Native::DisposableStack
            | Native::AsyncDisposableStack => Some(self.construct_native(p, native, args)),
            Native::RegExp => Some(self.construct_regexp_native(p, args, None)),
            Native::ThrowTypeError => Some(Err(
                self.type_error(p, "restricted arguments property".into())
            )),
            _ => None,
        }
    }

    /// The `Error` prototype and statics, the stack accessors and the call-site constructor.
    fn call_error_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::CallSiteConstructor => Some(self.call_site_constructor(p)),
            Native::ErrorToString => Some(self.error_to_string(p, this)),
            Native::ErrorCaptureStackTrace => Some(self.error_capture_stack_trace(p, args)),
            Native::ErrorIsError => Some(Ok(
                if self.error_is_error(args.first().copied().unwrap_or(Value::UNDEFINED)) {
                    Value::TRUE
                } else {
                    Value::FALSE
                },
            )),
            Native::ErrorStackGetter => Some(self.error_stack_getter(p, this)),
            Native::ErrorStackSetter => Some(self.error_stack_setter(p, this, args)),
            _ => None,
        }
    }

    /// The `CallSite` methods.
    fn call_call_site_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Routed {
        match native {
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
            | Native::CallSiteGetScriptNameOrSourceURL
            | Native::CallSiteIsConstructor
            | Native::CallSiteIsNative
            | Native::CallSiteToString => Some(self.call_site_native(p, native, this)),
            _ => None,
        }
    }
}
