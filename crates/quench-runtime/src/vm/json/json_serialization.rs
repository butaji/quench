//! Vm JSON: json serialization.

use super::*;

/// The longest indent a JSON.stringify gap keeps, in characters and in units.
const MAX_GAP_COUNT: f64 = 10.0;
const MAX_GAP_UNITS: usize = 10;

impl Vm {
    /// JSON.stringify(value, replacer, space): the plain writer (`json_stringify_steady`) first,
    /// which answers plain data with no replacer or gap; otherwise the replacer and the gap,
    /// read in order, then the one writer (`json_run`) under them.
    pub(in crate::vm) fn json_stringify(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if self.declined_fast.take() != Some(Native::JsonStringify)
            && let Some(text) = self.json_stringify_steady(args)
        {
            return Ok(text);
        }
        let argument = |index: usize| args.get(index).copied().unwrap_or(Value::UNDEFINED);
        let space = argument(JSON_SPACE_ARGUMENT);
        let (replacer, property_list) = self.json_replacer(p, argument(JSON_REPLACER_ARGUMENT))?;
        let gap = self.with_call_roots([space], |vm| vm.json_gap(p, space))?;
        let options = JsonOptions {
            replacer,
            property_list,
            gap,
        };
        self.json_run(
            Some(p),
            args.first().copied().unwrap_or(Value::UNDEFINED),
            options,
        )
        .map_err(|stop| match stop {
            JsonStop::Thrown(error) => error,
            JsonStop::Plain => unreachable!("a run with a program takes every step"),
        })
    }

    pub(super) fn json_replacer(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(Option<Value>, Option<Vec<Atom>>), JsError> {
        if self.is_function(value) {
            return Ok((Some(value), None));
        }
        if !self.is_object_like(value) || !self.is_array(p, value)? {
            return Ok((None, None));
        }
        self.with_call_roots([value], |vm| {
            let length = vm.array_like_length(p, value)?;
            let mut names = Vec::new();
            for index in 0..length {
                let item = vm.get_index(p, value, Value::number(index as f64))?;
                let name = vm.with_call_roots([item], |vm| -> Result<Option<Atom>, JsError> {
                    let accepted = item.as_number().is_some()
                        || vm.heap.is_string(item)
                        || vm.json_boxed_string_or_number(item).is_some();
                    if !accepted {
                        return Ok(None);
                    }
                    let name = vm.coerce_js_string(p, item)?;
                    Ok(Some(vm.intern_js_atom(&name)))
                })?;
                if let Some(name) = name
                    && !names.contains(&name)
                {
                    names.push(name);
                }
            }
            Ok((None, Some(names)))
        })
    }

    pub(super) fn json_boxed_string_or_number(&self, value: Value) -> Option<Value> {
        self.boxed_primitive_data(value)
            .and_then(|(brand, payload)| {
                matches!(
                    brand,
                    crate::BuiltinBrand::StringObject | crate::BuiltinBrand::NumberObject
                )
                .then_some(payload)
            })
    }

    pub(super) fn json_gap(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        let brand = self.boxed_primitive_data(value).map(|(brand, _)| brand);
        let number_box = brand == Some(crate::BuiltinBrand::NumberObject);
        let string_box = brand == Some(crate::BuiltinBrand::StringObject);
        let value = if number_box {
            Value::number(self.to_number(p, value)?)
        } else if string_box {
            let text = self.coerce_js_string(p, value)?;
            self.heap.alloc_string(text)
        } else {
            value
        };
        if let Some(number) = value.as_number() {
            let count = if number.is_nan() || number <= 0.0 {
                0
            } else {
                number.floor().min(MAX_GAP_COUNT) as usize
            };
            return Ok(" ".repeat(count));
        }
        if let Some(text) = self.heap.string(value) {
            return Ok(String::from_utf16_lossy(
                &text
                    .units()
                    .slice(0..text.units().len().min(MAX_GAP_UNITS))
                    .wide(),
            ));
        }
        Ok(String::new())
    }

    /// SerializeJSONProperty's steps for a member the writer does not write as it is
    /// (`json_write_member`): [[Get]] of `key` unless its value was read already (`value`),
    /// `toJSON`, the replacer, then SerializeJSONValue. Each may run guest code, after which the
    /// writer re-proves its plans (`JsonWriter::after_guest_code`).
    pub(super) fn json_serialize_property(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: JsonKey,
        value: Option<Value>,
        w: &mut JsonWriter,
    ) -> JsonStep {
        let _stack = self.enter_stack()?;
        let (to_json, replacer) = (w.to_json, w.options.replacer);
        let value = self.with_call_roots([holder], |vm| {
            vm.json_property_value(p, holder, key, value, to_json, replacer)
        })?;
        w.after_guest_code(self.json_epoch());
        self.with_call_roots([value], |vm| vm.json_serialize_value(p, value, w))
    }

    /// SerializeJSONProperty's value: `Get(holder, key)` unless `value` was read already,
    /// replaced by its `toJSON` call's result, then by the replacer's.
    pub(super) fn json_property_value(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key: JsonKey,
        value: Option<Value>,
        to_json: Atom,
        replacer: Option<Value>,
    ) -> Result<Value, JsError> {
        let value = match (value, key) {
            (Some(value), _) => value,
            (None, JsonKey::Index(index)) => {
                self.get_index(p, holder, Value::number(index as f64))?
            }
            (None, JsonKey::Name(atom)) => self.get_property(p, holder, atom)?,
        };
        let value = self.with_call_roots([value], |vm| vm.json_to_json(p, key, value, to_json))?;
        let Some(replacer) = replacer else {
            return Ok(value);
        };
        self.with_call_roots([value, replacer], |vm| {
            let key_value = vm.json_key_value(key);
            vm.call_value(p, replacer, holder, &[key_value, value])
        })
    }

    /// `value`, or the result of its `toJSON` method called with `key`, for an object or
    /// BigInt whose `toJSON` is callable.
    pub(super) fn json_to_json(
        &mut self,
        p: &ResidualProgram,
        key: JsonKey,
        value: Value,
        to_json: Atom,
    ) -> Result<Value, JsError> {
        if !self.is_object_like(value) && !matches!(self.heap.get(value), Some(Cell::BigInt(_))) {
            return Ok(value);
        }
        let method = self.get_property(p, value, to_json)?;
        if !self.is_function(method) {
            return Ok(value);
        }
        self.with_call_roots([method], |vm| {
            let key_value = vm.json_key_value(key);
            vm.call_value(p, method, value, &[key_value])
        })
    }

    /// Whether `Get(value, "toJSON")` finds nothing, decided without running guest code, for
    /// an object the serializer reads as it is, along a chain of arrays (such as
    /// `Array.prototype`) whose own shapes lack the key and of ordinary objects
    /// (`plain_property_lookup`). A boxed primitive, whose serialization coerces it, and any
    /// other object answer `false`. A caller that has not decided the boxed fact of `value`
    /// reads it here; one that has (`json_plain_plan`) calls `json_chain_lacks_to_json`.
    pub(super) fn json_lacks_to_json(&self, value: Value, to_json: Atom) -> bool {
        self.boxed_primitive_data(value).is_none() && self.json_chain_lacks_to_json(value, to_json)
    }

    /// `json_lacks_to_json` for an object already known not to be a boxed primitive: the chain
    /// walk alone.
    pub(super) fn json_chain_lacks_to_json(&self, value: Value, to_json: Atom) -> bool {
        let key = PropertyKey::string(to_json);
        let mut current = value;
        loop {
            let Some(array) = self.heap.array(current) else {
                return self.plain_property_lookup(current, key) == Some(None);
            };
            if array.is_arguments_object()
                || array.has_side_descriptors()
                || self.property_shape_slot(array.shape(), key).is_some()
            {
                return false;
            }
            current = array.proto();
            if current.is_null() {
                return true;
            }
        }
    }

    /// A key's string value, allocated last before the call that receives it. An index's is
    /// its atom's string, as ToPropertyKey's index keys are (`to_property_key`).
    pub(super) fn json_key_value(&mut self, key: JsonKey) -> Value {
        match key {
            // A pre-built index atom keeps its string; a larger index stays a transient
            // string, so stringifying a long array does not grow the atom table.
            JsonKey::Index(index) => match u32::try_from(index)
                .ok()
                .and_then(|small| self.array_index_atoms.get(small))
            {
                Some(atom) => self.atom_string(atom),
                None => {
                    let mut buffer = itoa::Buffer::new();
                    self.heap
                        .alloc_string(JsString::from_str(buffer.format(index)))
                }
            },
            JsonKey::Name(atom) => {
                let text = self.atom_value(atom);
                self.heap.alloc_string(text)
            }
        }
    }

    /// SerializeJSONValue of `value`, after `toJSON` and the replacer: plain data as it is
    /// (`json_write_primitive`, `json_write_plain_container`), else the specification's steps.
    /// Unwrapping a boxed primitive may run guest code.
    pub(super) fn json_serialize_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        w: &mut JsonWriter,
    ) -> JsonStep {
        if let Some(written) = self.json_write_primitive(value, &mut w.output) {
            return Ok(written);
        }
        if let Some(written) = self.json_write_plain_container(Some(p), value, w)? {
            return Ok(written);
        }
        if self.is_function(value) {
            return Ok(false);
        }
        let unboxed = self.json_unbox(p, value)?;
        if unboxed != value {
            w.after_guest_code(self.json_epoch());
            return self.json_serialize_value(p, unboxed, w);
        }
        if let Some(raw) = self.json_raw_text(value) {
            w.output.extend_from_slice(raw.as_bytes());
            return Ok(true);
        }
        self.json_serialize_heap_value(p, value, w)
    }

    /// SerializeJSONValue's last steps, for a value no earlier step writes: an object or
    /// array by the specification's steps (an exotic object is an array if IsArray says so),
    /// a BigInt's TypeError, or an omitted internal value.
    pub(super) fn json_serialize_heap_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        w: &mut JsonWriter,
    ) -> JsonStep {
        // Maps, Sets and iterators are ordinary objects to IsArray, records of their own families.
        let ordinary = self.heap.object_record(value).is_some()
            || self.heap.promise(value).is_some()
            || self.heap.collection(value).is_some()
            || self.heap.iterator(value).is_some();
        let is_array =
            if ordinary {
                false
            } else if let Some(array) = self.heap.array(value) {
                // An arguments object is an ordinary object to IsArray, so it serializes as one.
                !array.is_arguments_object()
            } else {
                match json_cell_form(self.heap.get(value)) {
                    JsonForm::BigInt => {
                        return Err(self.type_error(p, JSON_BIGINT_MESSAGE.into()).into());
                    }
                    JsonForm::Omitted => return Ok(false),
                    JsonForm::Object => self.is_array(p, value)?,
                }
            };
        let written = if is_array {
            self.json_write_array(Some(p), value, w)
        } else {
            self.json_write_object(Some(p), value, None, w)
        };
        written.map(|()| true)
    }

    pub(super) fn json_unbox(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        use crate::BuiltinBrand as B;
        match self.boxed_primitive_data(value) {
            Some((B::StringObject, _)) => {
                let text = self.coerce_js_string(p, value)?;
                Ok(self.heap.alloc_string(text))
            }
            Some((B::NumberObject, _)) => Ok(Value::number(self.to_number(p, value)?)),
            Some((B::BooleanObject | B::BigIntObject, payload)) => Ok(payload),
            _ => Ok(value),
        }
    }

    pub(super) fn json_raw_text(&self, value: Value) -> Option<String> {
        if !self.object_data(value).is_some_and(Object::is_raw_json) {
            return None;
        }
        let raw = self.lookup_atom("rawJSON")?;
        self.heap
            .string(self.own_property(value, raw)?)
            .map(|text| text.host_string().to_owned())
    }

    /// QuoteJSONString of the property name `atom`, written from the atom's own text.
    pub(super) fn write_json_key(&self, atom: Atom, output: &mut JsonText) {
        match self.atom_text(atom) {
            AtomText::Host(text) => write_json_utf8(text.as_bytes(), output),
            AtomText::Js(text) => write_json_string(text, output),
        }
    }
}

/// How SerializeJSONValue writes a heap value that no earlier step classified.
enum JsonForm {
    /// An object (an array, if IsArray says so).
    Object,
    /// SerializeJSONValue throws a TypeError.
    BigInt,
    /// No JSON value: a function, or an internal record no guest value is.
    Omitted,
}

/// The `JsonForm` of `cell`. Strings, symbols, arrays and promises are classified by earlier
/// steps; they are listed so the match stays exhaustive.
#[rustfmt::skip]
fn json_cell_form(cell: Option<&Cell>) -> JsonForm {
    use crate::heap::Cell as C;
    match cell {
        Some(C::BigInt(_)) => JsonForm::BigInt,
        Some(
            C::Promise(_) | C::Proxy { .. } | C::Date { .. } | C::Error(_)
            | C::ShadowRealm { .. } | C::WeakMap { .. } | C::WeakSet { .. } | C::WeakRef { .. }
            | C::FinalizationRegistry { .. } | C::RegExp { .. } | C::TypedArray { .. } | C::ArrayBuffer { .. }
            | C::DataView { .. } | C::TemporalDuration { .. } | C::TemporalPlainDate { .. }
            | C::TemporalPlainDateTime { .. } | C::TemporalPlainMonthDay { .. }
            | C::TemporalPlainYearMonth { .. } | C::TemporalZonedDateTime { .. }
            | C::TemporalInstant { .. } | C::WasmObject { .. } | C::WasmGlobal { .. }
            | C::WasmMemory { .. } | C::WasmTable { .. },
        ) => JsonForm::Object,
        None
        | Some(
            C::ArrayFromAsyncState(_) | C::AwaitState(_) | C::PromiseResolvingState { .. }
            | C::WasmElements(_) | C::WasmBits64(_) | C::WasmInstance(_) | C::WasmExtern(_)
            | C::AccessorPair { .. } | C::WasmTag { .. } | C::WasmException { .. }
            | C::WasmV128(_) | C::BindingReference { .. } | C::WasmHostFunction { .. },
        ) => JsonForm::Omitted,
    }
}
