use super::property_key::PropertyKey;
use super::*;

/// The radix a BigInt's `toString` takes by default, and the range it accepts.
const BIGINT_DEFAULT_RADIX: f64 = 10.0;
const BIGINT_MIN_RADIX: f64 = 2.0;
const BIGINT_MAX_RADIX: f64 = 36.0;

impl Vm {
    pub(super) fn install_bigint(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let constructor = self.native_value(Native::BigInt);
        self.install_bigint_for_realm(
            p,
            self.core.realm.globals,
            self.prototypes.object_proto,
            constructor,
        )
    }

    pub(super) fn install_bigint_for_realm(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, "BigInt")?;
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::BigInt), prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_realm_bigint_methods(global, constructor, prototype)?;
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            self.install_builtin_to_string_tag(prototype, "BigInt")?;
        }
        self.define_realm_bigint_global(p, global, constructor)
    }

    /// The `BigInt` methods of a realm: `asIntN` and `asUintN` on the constructor, and
    /// `toString`, `toLocaleString` and `valueOf` on the prototype.
    fn set_realm_bigint_methods(
        &mut self,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_realm_bigint_method(global, constructor, "asIntN", Native::BigIntAsIntN)?;
        self.set_realm_bigint_method(global, constructor, "asUintN", Native::BigIntAsUintN)?;
        self.set_realm_bigint_method(global, prototype, "toString", Native::BigIntToString)?;
        self.set_realm_bigint_method(
            global,
            prototype,
            "toLocaleString",
            Native::BigIntToLocaleString,
        )?;
        self.set_realm_bigint_method(global, prototype, "valueOf", Native::BigIntValueOf)
    }

    /// Binds `BigInt` on the realm's global object: the main realm's through the global
    /// binding, another realm's as a writable, configurable property.
    fn define_realm_bigint_global(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        if global == self.core.realm.globals {
            self.global(p, "BigInt", constructor)
        } else {
            let atom = self.intern_atom("BigInt");
            self.set_property_with_attributes(
                global,
                atom,
                constructor,
                PropertyAttributes {
                    writable: true,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            )?;
            Ok(())
        }
    }

    fn set_realm_bigint_method(
        &mut self,
        global: Value,
        object: Value,
        name: &str,
        native: Native,
    ) -> Result<(), JsError> {
        let function = self.native_with_realm(native, global, global);
        self.set_builtin_function_name(function, name)?;
        self.set_builtin_value_named(object, name, function)
    }

    pub(super) fn bigint_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::BigIntValueOf => self.bigint_value_of(p, this),
            Native::BigIntToString => self.bigint_to_string(p, this, args),
            Native::BigIntToLocaleString => self.bigint_to_locale_string(p, this, args),
            Native::BigIntAsIntN => self.bigint_as_n(p, args, true),
            Native::BigIntAsUintN => self.bigint_as_n(p, args, false),
            _ => Err(JsError("invalid BigInt method".into())),
        }
    }

    pub(super) fn bigint_value_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if matches!(self.core.heap.get(this), Some(Cell::BigInt(_))) {
            return Ok(this);
        }
        let value = self.boxed_primitive_value(this).unwrap_or(Value::UNDEFINED);
        if matches!(self.core.heap.get(value), Some(Cell::BigInt(_))) {
            Ok(value)
        } else {
            Err(self.type_error(
                p,
                "BigInt.prototype.valueOf called on incompatible receiver".into(),
            ))
        }
    }

    fn bigint_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let bigint = self.bigint_value_of(p, this)?;
        layer_hooks::intl_format_primitive(self, p, bigint, args)
    }

    fn bigint_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let bigint = self.bigint_value_of(p, this)?;
        let Some(Cell::BigInt(value)) = self.core.heap.get(bigint).cloned() else {
            return Err(self.type_error(p, "invalid BigInt receiver".into()));
        };
        let radix = args
            .first()
            .copied()
            .map(|value| self.to_number(p, value))
            .transpose()?
            .unwrap_or(BIGINT_DEFAULT_RADIX);
        let radix = if radix.is_nan() {
            BIGINT_DEFAULT_RADIX
        } else {
            radix.trunc()
        };
        if !(BIGINT_MIN_RADIX..=BIGINT_MAX_RADIX).contains(&radix) {
            return Err(self.range_error(
                p,
                "toString() radix argument must be between 2 and 36".into(),
            ));
        }
        Ok(self
            .heap
            .alloc_string(value.to_str_radix(radix as u32).into()))
    }

    fn bigint_as_n(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        signed: bool,
    ) -> Result<Value, JsError> {
        let width = self.bigint_width(p, args.first().copied())?;
        let operand = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        // A BigInt operand is wrapped from its own cell; any other value converts first.
        let wrapped = match self.core.heap.get(operand) {
            Some(Cell::BigInt(value)) => {
                crate::staged::bigint_small::wrap_bits(value, width, signed)
            }
            _ => {
                let value = self.to_bigint(p, operand)?;
                crate::staged::bigint_small::wrap_bits(
                    &crate::bigint::JsBigInt::from(&value),
                    width,
                    signed,
                )
            }
        };
        match wrapped {
            Ok(wrapped) => Ok(self.core.heap.alloc_bigint(wrapped)),
            Err(_) => Err(self.range_error(p, "Maximum BigInt size exceeded".into())),
        }
    }

    /// `BigInt.asIntN` (`signed`) or `BigInt.asUintN` where it runs no guest code and cannot
    /// throw: a width that is a Number integer in [0, 2^53) and a BigInt value. `None` for any other
    /// pair, which the native's general call answers (conversions, errors).
    pub fn bigint_as_n_steady(
        &mut self,
        width: Value,
        value: Value,
        signed: bool,
    ) -> Option<Value> {
        let width = width
            .as_number()
            .filter(|width| (0.0..MAX_SAFE_INTEGER).contains(width) && width.fract() == 0.0)?
            as usize;
        let Some(Cell::BigInt(value)) = self.core.heap.get(value) else {
            return None;
        };
        let wrapped = crate::staged::bigint_small::wrap_bits(value, width, signed).ok()?;
        Some(self.core.heap.alloc_bigint(wrapped))
    }

    /// `BigInt(n)` of a Number `n` that is a safe integer: its one digit, made in place. `None`
    /// for any other argument, which the native's general call answers.
    pub fn bigint_of_safe_integer(&mut self, value: Value) -> Option<Value> {
        let integer = crate::vm::operations::safe_integer(value.as_number()?)?;
        Some(
            self.core
                .heap
                .alloc_bigint(crate::bigint::JsBigInt::from_digits(
                    integer < 0,
                    &[integer.unsigned_abs()],
                )),
        )
    }

    fn bigint_width(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<usize, JsError> {
        let value = value.ok_or_else(|| self.type_error(p, "BigInt.asN requires bits".into()))?;
        let number = self.to_number(p, value)?;
        if number.is_infinite() {
            return Err(self.range_error(p, "invalid BigInt width".into()));
        }
        let integer = if number.is_nan() { 0.0 } else { number.trunc() };
        if !(0.0..=MAX_SAFE_INTEGER).contains(&integer) {
            return Err(self.range_error(p, "invalid BigInt width".into()));
        }
        Ok(integer as usize)
    }
}
