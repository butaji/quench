use super::native_rows::Holder;
use super::object_descriptors::PropertyDescriptorRecord;
use super::object_keys::EnumerableOwnPropertyKind;
use super::object_symbols::PropertyCopyKind;
use super::property_key::PropertyKey;
use super::*;
mod for_in_keys;
pub(super) use for_in_keys::ForInMemo;

mod class_fields;
mod for_in_enumeration;
mod object_construction;
mod property_definition;
mod prototype_methods;

impl Vm {
    pub fn call_object_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(result) = self.call_object_listing_native(p, native, args) {
            return result;
        }
        if let Some(result) = self.call_object_prototype_native(p, native, args) {
            return result;
        }
        if let Some(result) = self.call_object_integrity_native(p, native, args) {
            return result;
        }
        if let Some(kind) = EnumerableOwnPropertyKind::of(native) {
            return self.enumerable_own_native(p, native, kind, args);
        }
        Err(JsError("invalid object native".into()))
    }

    /// The `Object` natives that box, list, describe, define or build from their arguments. `None`
    /// for any other native.
    fn call_object_listing_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        Some(match native {
            Native::Object => self.object_constructor_call(p, args),
            Native::ObjectGetOwnPropertyNames => {
                self.object_names(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            Native::ObjectGetOwnPropertySymbols => {
                self.object_symbols(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            Native::ObjectGetOwnPropertyDescriptor => {
                self.object_get_own_property_descriptor(p, args)
            }
            Native::ObjectGetOwnPropertyDescriptors => {
                self.object_get_own_property_descriptors(p, args)
            }
            Native::ObjectDefineProperty => self.object_define_property(p, args),
            Native::ObjectDefineProperties => self.object_define_properties(p, args),
            Native::ObjectFromEntries => {
                self.object_from_entries(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            Native::ObjectGroupBy => self.group_by(p, args, GroupByKind::Object),
            _ => return None,
        })
    }

    /// `Object.keys`, `Object.values` and `Object.entries` (`native`, of `kind`) of the first argument:
    /// the plain listing where it answers, else the general path.
    fn enumerable_own_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: EnumerableOwnPropertyKind,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.job_queue.declined_fast.take() != Some(native)
            && self.is_object_like(object)
            && let Some(listed) = self.plain_enumerable_own_properties(object, kind)
        {
            return Ok(listed);
        }
        self.enumerable_own_properties(p, object, kind)
    }

    /// The `Object` call: a boxed value, or a new object for a nullish argument.
    fn object_constructor_call(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if value.is_null() || value.is_undefined() {
            Ok(self.object())
        } else if matches!(self.core.heap.get(value), Some(Cell::BigInt(_))) {
            self.box_bigint_object(p, value)
        } else {
            self.box_object(value)
        }
    }

    /// The `Object` natives that read or set prototypes, create objects, assign, test own keys or
    /// compare values. `None` for any other native.
    fn call_object_prototype_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        Some(match native {
            Native::ObjectCreate => self.object_create_call(p, args),
            Native::ObjectAssign => self.object_assign(p, args),
            Native::ObjectGetPrototypeOf => {
                self.object_get_prototype_of(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            Native::ObjectSetPrototypeOf => self.object_set_prototype_of(
                p,
                args.first().copied().unwrap_or(Value::UNDEFINED),
                args.get(1).copied().unwrap_or(Value::UNDEFINED),
            ),
            Native::ObjectHasOwn => self.object_has_own_call(p, args),
            Native::ObjectIs => {
                let left = args.first().copied().unwrap_or(Value::UNDEFINED);
                let right = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                Ok(if self.same_value(left, right) {
                    Value::TRUE
                } else {
                    Value::FALSE
                })
            }
            _ => return None,
        })
    }

    /// The `Object` natives that change extensibility or integrity, or test them. `None` for any
    /// other native.
    fn call_object_integrity_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        Some(match native {
            Native::ObjectPreventExtensions => self.object_prevent_extensions(p, args),
            Native::ObjectIsExtensible => self.object_is_extensible(p, args),
            Native::ObjectSeal => self.object_set_integrity(p, args, false),
            Native::ObjectIsSealed => self.object_is_integrity_level(p, args, false),
            Native::ObjectFreeze => self.object_set_integrity(p, args, true),
            Native::ObjectIsFrozen => self.object_is_integrity_level(p, args, true),
            _ => return None,
        })
    }

    /// `Object.create` of the prototype argument, with the property descriptors of the second
    /// argument defined when it is given.
    fn object_create_call(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let proto = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(object) = self.object_create(proto) else {
            return Err(JsError("Object prototype is not an object".into()));
        };
        if let Some(descriptors) = args.get(1).copied()
            && !descriptors.is_undefined()
        {
            return self.object_define_properties(p, &[object, descriptors]);
        }
        Ok(object)
    }

    /// `Object.hasOwn` of the target (nullish is an error) and the key argument.
    fn object_has_own_call(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target = args.first().copied().unwrap_or(Value::UNDEFINED);
        if target.is_null() || target.is_undefined() {
            return Err(self.type_error(p, "Object.hasOwn target is nullish".into()));
        }
        let target = self.box_object(target)?;
        let target_root = self.core.heap.root(target);
        let key = self.to_property_key(p, args.get(1).copied().unwrap_or(Value::UNDEFINED));
        let target = self.core.heap.root_value(target_root).unwrap();
        self.core.heap.release_root(target_root);
        let found = self.own_property_enumerable(p, target, key?)?.is_some();
        Ok(if found { Value::TRUE } else { Value::FALSE })
    }
}

/// The array index `name` holds in canonical decimal form: the property keys that name
/// array elements (an integer below 2^32 - 1, without leading zeros).
pub fn array_index(name: &str) -> Option<u32> {
    if name.is_empty() || name != "0" && name.starts_with('0') {
        return None;
    }
    let mut index = 0_u32;
    for byte in name.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        index = index.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
    }
    (index < u32::MAX).then_some(index)
}
