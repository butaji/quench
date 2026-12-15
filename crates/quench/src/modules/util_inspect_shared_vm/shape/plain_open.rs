//! The openings of every other shape: functions, objects, brands, errors, buffers and the rest.

use super::*;
use crate::modules::js::number_option;

impl Inspector {
    pub(super) fn open_function(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let base = function_base(c, probe.value, probe.constructor, probe.tag)?;
        if probe.bare(&keys) {
            return self.stylize(c, &base, "special").map(Opened::Done);
        }
        Ok(Opened::Body(Body {
            base,
            ..Body::object(keys, plain_braces())
        }))
    }

    pub(super) fn open_object(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let braces = if c.has_builtin_brand_rooted(probe.value, BuiltinBrand::ArgumentsObject)? {
            ("[Arguments] {".to_owned(), "}".to_owned())
        } else if !probe.tag.is_empty() {
            probe.braces("Object")
        } else {
            plain_braces()
        };
        if probe.bare(&keys) {
            return Ok(Opened::Done(format!("{}}}", braces.0)));
        }
        Ok(Opened::Body(Body::object(keys, braces)))
    }

    pub(super) fn open_regexp(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let text = call_primordial(c, "regexpToString", probe.value, &[])?;
        let base = prefixed(probe.constructor, probe.tag, "RegExp", c.to_string(text)?);
        if probe.bare(&keys) || self.options.depth_exceeded(probe.recurse_times) {
            return self.stylize(c, &base, "regexp").map(Opened::Done);
        }
        Ok(Opened::Body(Body {
            base,
            ..Body::object(keys, plain_braces())
        }))
    }

    pub(super) fn open_date(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let valid = match c.builtin_data_rooted(probe.value)? {
            Some(BuiltinData::Primitive { value: time, .. }) => {
                number_option(c, time).is_some_and(|time| !time.is_nan())
            }
            _ => false,
        };
        let text = call_primordial(
            c,
            if valid {
                "dateToISOString"
            } else {
                "dateToString"
            },
            probe.value,
            &[],
        )?;
        let base = prefixed(probe.constructor, probe.tag, "Date", c.to_string(text)?);
        if probe.bare(&keys) {
            return self.stylize(c, &base, "date").map(Opened::Done);
        }
        Ok(Opened::Body(Body {
            base,
            ..Body::object(keys, plain_braces())
        }))
    }

    pub(super) fn open_error(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        mut keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let base = self.format_error(c, probe.value, probe.constructor, probe.tag, &mut keys)?;
        if probe.bare(&keys) {
            return Ok(Opened::Done(base));
        }
        Ok(Opened::Body(Body {
            base,
            ..Body::object(keys, plain_braces())
        }))
    }

    pub(super) fn open_array_buffer(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        mut keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let shared = c.has_builtin_brand_rooted(probe.value, BuiltinBrand::SharedArrayBuffer)?;
        let prefix = prefix(
            probe.constructor,
            probe.tag,
            if shared {
                "SharedArrayBuffer"
            } else {
                "ArrayBuffer"
            },
            "",
        );
        if probe.typed_array && probe.bare(&keys) {
            let length = get(c, probe.value, "byteLength")?;
            let (length, _) = primitive_text(c, length, false)?;
            let length = self.stylize(c, &length, "number")?;
            return Ok(Opened::Done(format!("{prefix}{{ byteLength: {length} }}")));
        }
        let formatter = if probe.typed_array {
            Formatter::None
        } else {
            Formatter::ArrayBuffer
        };
        let key = c.string_rooted("byteLength");
        keys.insert(0, key);
        Ok(Opened::Body(Body {
            formatter,
            ..Body::object(keys, (format!("{prefix}{{"), "}".to_owned()))
        }))
    }

    pub(super) fn open_data_view(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        mut keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let mut front = ["byteLength", "byteOffset", "buffer"]
            .map(|name| c.string_rooted(name))
            .to_vec();
        front.append(&mut keys);
        Ok(Opened::Body(Body::object(front, probe.braces("DataView"))))
    }

    pub(super) fn open_promise(
        &mut self,
        _: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        Ok(Opened::Body(Body {
            formatter: Formatter::Promise,
            ..Body::object(keys, probe.braces("Promise"))
        }))
    }

    pub(super) fn open_weak(
        &mut self,
        _: &mut Context<'_>,
        probe: &Probe<'_>,
        shape: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let map = shape == ValueShape::WeakMap;
        let braces = probe.braces(if map { "WeakMap" } else { "WeakSet" });
        Ok(Opened::Body(Body {
            formatter: Formatter::WeakCollection { map },
            ..Body::object(keys, braces)
        }))
    }

    pub(super) fn open_module(
        &mut self,
        _: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        Ok(Opened::Body(Body::object(keys, probe.braces("Module"))))
    }

    pub(super) fn open_boxed(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        mut keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let base = self.boxed_base(c, probe.value, &mut keys, probe.constructor, probe.tag)?;
        if probe.bare(&keys) {
            return Ok(Opened::Done(base));
        }
        Ok(Opened::Body(Body {
            base,
            ..Body::object(keys, plain_braces())
        }))
    }

    pub(super) fn open_other(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        if !probe.bare(&keys) {
            return Ok(Opened::Body(Body::object(keys, probe.braces("Object"))));
        }
        if let Some(address) = c.external_address_rooted(probe.value) {
            return self
                .stylize(c, &format!("[External: {address:x}]"), "special")
                .map(Opened::Done);
        }
        Ok(Opened::Done(format!(
            "{}{{}}",
            prefix(probe.constructor, probe.tag, "Object", "")
        )))
    }
}
