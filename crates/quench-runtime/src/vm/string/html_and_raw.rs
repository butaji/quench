//! String builtins: html and raw.

use super::*;

impl Vm {
    pub(in crate::vm) fn string_html_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        let method = string_html_method(native)?;
        Some((|| {
            let receiver = self.coerce_js_string(p, receiver)?;
            let mut units = Vec::with_capacity(receiver.units().len());
            let opening = match method.attribute {
                Some(attribute) => format!("<{} {}=\"", method.tag, attribute),
                None => format!("<{}>", method.tag),
            };
            units.extend(opening.encode_utf16());
            if method.attribute.is_some() {
                let argument =
                    self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                for unit in argument.units().iter() {
                    if unit == HTML_ATTRIBUTE_QUOTE {
                        units.extend(HTML_QUOTE_ENTITY.encode_utf16());
                    } else {
                        units.push(unit);
                    }
                }
                units.extend("\">".encode_utf16());
            }
            receiver.units().extend_into(&mut units);
            units.extend(format!("</{}>", method.tag).encode_utf16());
            Ok(self.heap.alloc_string(JsString::from_units(&units)))
        })())
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn string_raw(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied(), |vm| {
            let template = args.first().copied().unwrap_or(Value::UNDEFINED);
            vm.require_object_coercible(p, template)?;
            let template = if vm.is_object_like(template) {
                template
            } else {
                vm.box_primitive_object(template)?
            };
            let atom = crate::vm::static_atoms::static_atom!("raw");
            let raw = vm.get_property(p, template, atom)?;
            vm.require_object_coercible(p, raw)?;
            let raw = if vm.is_object_like(raw) {
                raw
            } else {
                vm.box_primitive_object(raw)?
            };
            vm.with_call_roots([raw], |vm| vm.join_raw_segments(p, raw, args))
        })
    }

    /// The text `String.raw` joins: each of `raw`'s segments, with the substitutions `args`
    /// past the template between them.
    fn join_raw_segments(
        &mut self,
        p: &ResidualProgram,
        raw: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let atom = self.atom.length;
        let length = self.get_property(p, raw, atom)?;
        let length = self.regexp_to_length_value(p, length)?;
        let mut output = JsString::from_text("");
        for index in 0..length {
            let atom = self.index_key_atom(index);
            let segment = self.get_property(p, raw, atom)?;
            let segment = self.coerce_js_string(p, segment)?;
            output.push_js_string(&segment);
            if index + 1 < length
                && let Some(substitution) = args.get(index + 1)
            {
                let substitution = self.coerce_js_string(p, *substitution)?;
                output.push_js_string(&substitution);
            }
        }
        Ok(self.heap.alloc_string(output))
    }
}
