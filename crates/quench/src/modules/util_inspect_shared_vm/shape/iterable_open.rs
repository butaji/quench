//! The openings of the iterable shapes: an array, a collection, a typed array and an iterator.

use super::*;

impl Inspector {
    pub(super) fn open_array(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: IterableShape,
    ) -> Result<Opened, RootedError> {
        let length = array_length(c, probe.value)?;
        let prefix = if probe.constructor != Some("Array") || !probe.tag.is_empty() {
            prefix(
                probe.constructor,
                probe.tag,
                "Array",
                &format!("({length})"),
            )
        } else {
            String::new()
        };
        let keys = c.own_non_index_keys_rooted(probe.value, !self.options.show_hidden)?;
        if length == 0 && probe.bare(&keys) {
            return Ok(Opened::Done(format!("{prefix}[]")));
        }
        Ok(Opened::Body(Body {
            formatter: Formatter::Array,
            extras: Extras::Array,
            ..Body::object(keys, (format!("{prefix}["), "]".to_owned()))
        }))
    }

    pub(super) fn open_collection(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        shape: IterableShape,
    ) -> Result<Opened, RootedError> {
        let (name, size, formatter) = match (c.builtin_data_rooted(probe.value)?, shape) {
            (Some(BuiltinData::Set(entries)), _) => ("Set", entries.len(), Formatter::Set(entries)),
            (Some(BuiltinData::Map(entries)), _) => ("Map", entries.len(), Formatter::Map(entries)),
            (_, IterableShape::Set) => ("Set", 0, Formatter::Set(Vec::new())),
            _ => ("Map", 0, Formatter::Map(Vec::new())),
        };
        let prefix = prefix(probe.constructor, probe.tag, name, &format!("({size})"));
        let keys = self.keys(c, probe.value)?;
        if size == 0 && probe.bare(&keys) {
            return Ok(Opened::Done(format!("{prefix}{{}}")));
        }
        Ok(Opened::Body(Body {
            formatter,
            ..Body::object(keys, (format!("{prefix}{{"), "}".to_owned()))
        }))
    }

    pub(super) fn open_typed_array(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: IterableShape,
    ) -> Result<Opened, RootedError> {
        let keys = c.own_non_index_keys_rooted(probe.value, !self.options.show_hidden)?;
        let length = c
            .buffer_storage_rooted(probe.value)?
            .map(|storage| storage.length)
            .unwrap_or_default();
        let fallback = if probe.constructor.is_none() {
            typed_array_name(c, probe.value)?
        } else {
            ""
        };
        let prefix = prefix(
            probe.constructor,
            probe.tag,
            fallback,
            &format!("({length})"),
        );
        if length == 0 && keys.is_empty() && !self.options.show_hidden {
            return Ok(Opened::Done(format!("{prefix}[]")));
        }
        let braces = (format!("{prefix}["), "]".to_owned());
        Ok(Opened::Body(Body {
            formatter: Formatter::TypedArray { length },
            extras: Extras::Array,
            ..Body::object(keys, braces)
        }))
    }

    pub(super) fn open_iterator(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        shape: IterableShape,
    ) -> Result<Opened, RootedError> {
        let keys = self.keys(c, probe.value)?;
        let kind = if shape == IterableShape::MapIterator {
            "Map"
        } else {
            "Set"
        };
        Ok(Opened::Body(Body {
            formatter: Formatter::Iterator,
            ..Body::object(keys, iterator_braces(kind, probe.tag))
        }))
    }
}
