//! Vm JSON: json parse revive.

use super::*;

impl Vm {
    pub(super) fn json_object(&mut self) -> Value {
        let prototype = self.realm_object_prototype(self.realm.globals);
        self.heap.alloc_object(Self::empty_object(prototype))
    }

    pub(in crate::vm) fn json_raw_json(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let wide = text.units().wide();
        let units: &[u16] = &wide;
        // One primitive that is the whole text, with no whitespace around it, reported as
        // V8's `JsonParser::ParseRawJson` reports anything else.
        let Some(&first) = units.first() else {
            return self.syntax_error_result(p, JSON_INVALID_RAW_TEXT);
        };
        let primitive = matches!(
            first,
            JSON_QUOTE | JSON_MINUS | JSON_DIGIT_START
                ..=JSON_DIGIT_END | JSON_NULL_INITIAL | JSON_TRUE_INITIAL | JSON_FALSE_INITIAL
        );
        let checked = if primitive {
            JsonParser::new(units, &mut JsonLiteralCheck { proto_key: false })
                .parse_prefix()
                .map(|(_, length)| length)
        } else {
            Err(JsonParseError {
                syntax: JsonSyntax::Unexpected,
                position: 0,
            })
        };
        match checked {
            Ok(length) if length == units.len() => {}
            Ok(_) => return self.syntax_error_result(p, JSON_INVALID_RAW_TEXT),
            Err(error) => {
                return self.syntax_error_result(
                    p,
                    &json_syntax_message(units, error.syntax, error.position),
                );
            }
        }
        let object = self.json_object();
        self.with_call_roots([object], |vm| {
            if let Some(data) = vm.object_data_mut(object) {
                data.set_proto(Value::NULL);
                data.set_raw_json();
            }
            let raw_atom = vm.intern_atom("rawJSON");
            let raw_text_value = vm.heap.alloc_string(text);
            vm.with_call_roots([raw_text_value], |vm| {
                let key = vm.heap.alloc_string(vm.atom_name(raw_atom).into());
                let descriptor = PropertyDescriptorRecord {
                    writable: Some(false),
                    configurable: Some(false),
                    ..PropertyDescriptorRecord::data(raw_text_value)
                };
                vm.define_own_property_record(p, object, key, descriptor)?;
                vm.object_prevent_extensions(p, &[object])
            })
            .map(|_| object)
        })
    }

    pub(in crate::vm) fn json_is_raw_json(&self, args: &[Value]) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let is_raw = self.object_data(value).is_some_and(Object::is_raw_json);
        Ok(if is_raw { Value::TRUE } else { Value::FALSE })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn json_parse(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let reviver = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(reviver) {
            // Nothing revisits the parse, so values go straight to the heap.
            let mut builder = JsonHeapBuilder::new(self);
            let parsed = parse_json_text(&text, &mut builder);
            let built = builder.finish(parsed);
            return match built {
                Ok(value) => Ok(value),
                Err(JsonBuildError::Parse(error)) => self.json_syntax_error(p, &text, error),
                Err(JsonBuildError::Runtime(error)) => Err(error),
            };
        }
        // One parse builds the heap values and the snapshot the reviver walks.
        let mut builder = JsonRevivalBuilder::new(self);
        let parsed = parse_json_text(&text, &mut builder);
        let (value, mut snapshot) = match builder.finish(parsed, text.clone()) {
            Ok(built) => built,
            Err(JsonBuildError::Parse(error)) => return self.json_syntax_error(p, &text, error),
            Err(JsonBuildError::Runtime(error)) => return Err(error),
        };
        let reviver_root = self.heap.root(reviver);
        let holder = self.json_object();
        let empty = self.intern_atom("");
        let result = self.with_call_roots([holder], |vm| {
            vm.set_property(holder, empty, value)?;
            vm.json_internalize(
                p,
                holder,
                empty,
                Some(snapshot.root),
                &snapshot,
                reviver_root,
            )
        });
        self.heap.release_root(reviver_root);
        for root in snapshot.roots.drain(..) {
            self.heap.release_root(root);
        }
        result
    }

    /// The value of the JSON text that `text` starts with, which compilation checked
    /// (`json_literal_length`): what the array or object literal of that text evaluates to.
    pub(in crate::vm) fn json_literal(&mut self, text: &str) -> Result<Value, JsError> {
        let mut builder = JsonHeapBuilder::new(self);
        let parsed = JsonParser::new(Utf8Byte::of(text), &mut builder).parse_prefix();
        builder.finish(parsed.map(|(value, _)| value)).map_err(|_| {
            JsError::validation(
                "a data literal is not the JSON text its compilation checked".into(),
            )
        })
    }

    /// The SyntaxError of `error`, at a UTF-16 position of `text`.
    #[cold]
    pub(super) fn json_syntax_error(
        &mut self,
        p: &ResidualProgram,
        text: &JsString,
        error: JsonParseError,
    ) -> Result<Value, JsError> {
        let units = text.units().wide();
        self.syntax_error_result(
            p,
            &json_syntax_message(&units, error.syntax, error.position),
        )
    }

    /// The source text of the primitive at snapshot `node`, when the holder's `current` value is
    /// still SameValue to the primitive's parse-time value.
    pub(super) fn json_source_text(
        &self,
        snapshot: &JsonSnapshot,
        node: u32,
        current: Value,
    ) -> Option<JsString> {
        let (value, source) = snapshot.primitive(node)?;
        self.same_value(current, value)
            .then(|| snapshot.source_text(source))
    }

    /// InternalizeJSONProperty of `holder[key]`, walking the parse-time `snapshot` from `source`,
    /// the node of the value the parse made there (`None` once the walk leaves the parse). The
    /// key is an atom, as the walk's callers hold it: an index's is `index_key_atom`'s.
    pub(super) fn json_internalize(
        &mut self,
        p: &ResidualProgram,
        holder: Value,
        key_atom: Atom,
        source: Option<u32>,
        snapshot: &JsonSnapshot,
        reviver_root: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        let holder_root = self.heap.root(holder);
        let mut value_root = None;
        let mut key_root = None;
        let mut context_root = None;
        let result = (|| {
            let holder = self.heap.root_value(holder_root).unwrap();
            let value = self.get_property(p, holder, key_atom)?;
            let value_handle = self.heap.root(value);
            value_root = Some(value_handle);
            let source_text = source.and_then(|node| self.json_source_text(snapshot, node, value));
            if self.is_array(p, value)? {
                let array = self.heap.root_value(value_handle).unwrap();
                let length = self.array_like_length(p, array)?;
                for index in 0..length {
                    let array = self.heap.root_value(value_handle).unwrap();
                    let child_key = self.index_key_atom(index);
                    let child_source = source.and_then(|node| snapshot.array_child(node, index));
                    let child = self.json_internalize(
                        p,
                        array,
                        child_key,
                        child_source,
                        snapshot,
                        reviver_root,
                    )?;
                    self.json_update_property(p, value_handle, child_key, child)?;
                }
            } else if self.is_object_like(value) {
                let object = self.heap.root_value(value_handle).unwrap();
                let keys = self.json_enumerable_keys(p, object)?;
                for key_atom in keys {
                    let object = self.heap.root_value(value_handle).unwrap();
                    let child_source =
                        source.and_then(|node| snapshot.object_child(node, key_atom));
                    let child = self.json_internalize(
                        p,
                        object,
                        key_atom,
                        child_source,
                        snapshot,
                        reviver_root,
                    )?;
                    self.json_update_property(p, value_handle, key_atom, child)?;
                }
            }
            let key_value = self.atom_string(key_atom);
            let key_handle = self.heap.root(key_value);
            key_root = Some(key_handle);
            let context = self.json_object();
            let context_handle = self.heap.root(context);
            context_root = Some(context_handle);
            if let Some(source) = source_text {
                let source_atom = self.intern_atom("source");
                let source_value = self.heap.alloc_string(source);
                let source_root = self.heap.root(source_value);
                let context = self.heap.root_value(context_handle).unwrap();
                let source_value = self.heap.root_value(source_root).unwrap();
                let set = self.set_property(context, source_atom, source_value);
                self.heap.release_root(source_root);
                set?;
            }
            let reviver = self.heap.root_value(reviver_root).unwrap();
            let holder = self.heap.root_value(holder_root).unwrap();
            let value = self.heap.root_value(value_handle).unwrap();
            self.call_value(
                p,
                reviver,
                holder,
                &[
                    self.heap.root_value(key_handle).unwrap(),
                    value,
                    self.heap.root_value(context_handle).unwrap(),
                ],
            )
        })();
        for root in [Some(holder_root), value_root, key_root, context_root]
            .into_iter()
            .flatten()
        {
            self.heap.release_root(root);
        }
        result
    }

    pub(super) fn json_update_property(
        &mut self,
        p: &ResidualProgram,
        holder: RootId,
        key: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        self.with_call_roots([value], |vm| {
            let key = vm.atom_string(key);
            vm.with_call_roots([key], |vm| {
                let holder = vm.heap.root_value(holder).unwrap();
                if value.is_undefined() {
                    vm.object_delete_property(p, &[holder, key]).map(|_| ())
                } else {
                    vm.define_own_property_record(
                        p,
                        holder,
                        key,
                        PropertyDescriptorRecord::data(value),
                    )
                    .map(|_| ())
                }
            })
        })
    }
}
