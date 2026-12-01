//! `formatRaw`'s shapes: what a value prints as, decided once by probing its brands in
//! Node's order, and each shape's opening (its base text, braces and entry formatter), one
//! table entry per shape.

use super::{
    Context, Extras, Formatter, Inspector, array_length, call_primordial, function_base, get,
    is_error, iterator_braces, number_of, prefix, primitive_text, primordial, type_of,
    typed_array_name,
};
use quench_runtime::{BuiltinBrand, BuiltinData, RootId, RootedError, ValueType};

/// What `formatRaw` prints a value with an iteration protocol of its own as: its branch in
/// Node's chain, decided by probing the value's brands before any output is built
/// (`classify_iterable`). Order is `ITERABLE_OPENS`'s.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IterableShape {
    Array,
    Set,
    Map,
    TypedArray,
    MapIterator,
    SetIterator,
}

/// What `formatRaw` prints any other value as (`classify_plain`). Order is `PLAIN_OPENS`'s.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueShape {
    Function,
    Object,
    RegExp,
    Date,
    Error,
    ArrayBuffer,
    DataView,
    Promise,
    WeakSet,
    WeakMap,
    Module,
    Boxed,
    Other,
}

/// The facts `formatRaw` reads once per value, before any shape opens it.
pub(super) struct Probe<'t> {
    pub(super) value: RootId,
    pub(super) recurse_times: usize,
    pub(super) typed_array: bool,
    pub(super) constructor: Option<&'t str>,
    pub(super) tag: &'t str,
    /// Whether `showHidden` collected prototype properties to print after the own keys.
    pub(super) has_proto_props: bool,
}

impl Probe<'_> {
    /// Whether nothing follows the value's opening: no keys and no prototype properties.
    pub(super) fn bare(&self, keys: &[RootId]) -> bool {
        keys.is_empty() && !self.has_proto_props
    }

    /// `{` behind the constructor and tag prefix `fallback` takes for a null prototype.
    pub(super) fn braces(&self, fallback: &str) -> (String, String) {
        (
            format!("{}{{", prefix(self.constructor, self.tag, fallback, "")),
            "}".to_owned(),
        )
    }
}

pub(super) fn plain_braces() -> (String, String) {
    ("{".to_owned(), "}".to_owned())
}

/// A shape's opening: the finished text, or what the shared body prints around.
pub(super) enum Opened {
    Done(String),
    Body(Body),
}

/// What `format_body` prints: base text, the entries `formatter` lists, then `keys`.
pub(super) struct Body {
    pub(super) base: String,
    pub(super) formatter: Formatter,
    pub(super) braces: (String, String),
    pub(super) extras: Extras,
    pub(super) keys: Vec<RootId>,
}

impl Body {
    /// A body that lists only `keys`, inside `braces`.
    pub(super) fn object(keys: Vec<RootId>, braces: (String, String)) -> Self {
        Body {
            base: String::new(),
            formatter: Formatter::None,
            braces,
            extras: Extras::Object,
            keys,
        }
    }
}

type IterableOpen =
    fn(&mut Inspector, &mut Context<'_>, &Probe<'_>, IterableShape) -> Result<Opened, RootedError>;
type PlainOpen = fn(
    &mut Inspector,
    &mut Context<'_>,
    &Probe<'_>,
    ValueShape,
    Vec<RootId>,
) -> Result<Opened, RootedError>;

/// Each iterable shape's opening, by `IterableShape` index.
pub(super) const ITERABLE_OPENS: [IterableOpen; 6] = [
    Inspector::open_array,
    Inspector::open_collection,
    Inspector::open_collection,
    Inspector::open_typed_array,
    Inspector::open_iterator,
    Inspector::open_iterator,
];

/// Each plain shape's opening, by `ValueShape` index.
pub(super) const PLAIN_OPENS: [PlainOpen; 13] = [
    Inspector::open_function,
    Inspector::open_object,
    Inspector::open_regexp,
    Inspector::open_date,
    Inspector::open_error,
    Inspector::open_array_buffer,
    Inspector::open_data_view,
    Inspector::open_promise,
    Inspector::open_weak,
    Inspector::open_weak,
    Inspector::open_module,
    Inspector::open_boxed,
    Inspector::open_other,
];

/// The iterable shapes after `Array`, in Node's order.
const ITERABLE_BRANDS: [(BuiltinBrand, IterableShape); 5] = [
    (BuiltinBrand::Set, IterableShape::Set),
    (BuiltinBrand::Map, IterableShape::Map),
    (BuiltinBrand::TypedArray, IterableShape::TypedArray),
    (BuiltinBrand::MapIterator, IterableShape::MapIterator),
    (BuiltinBrand::SetIterator, IterableShape::SetIterator),
];
/// The plain shapes Node tests before `isError`, in its order.
const PLAIN_BRANDS_BEFORE_ERROR: [(BuiltinBrand, ValueShape); 2] = [
    (BuiltinBrand::RegExp, ValueShape::RegExp),
    (BuiltinBrand::Date, ValueShape::Date),
];
/// The plain shapes Node tests after `isError`, in its order.
const PLAIN_BRANDS_AFTER_ERROR: [(BuiltinBrand, ValueShape); 7] = [
    (BuiltinBrand::AnyArrayBuffer, ValueShape::ArrayBuffer),
    (BuiltinBrand::DataView, ValueShape::DataView),
    (BuiltinBrand::Promise, ValueShape::Promise),
    (BuiltinBrand::WeakSet, ValueShape::WeakSet),
    (BuiltinBrand::WeakMap, ValueShape::WeakMap),
    (BuiltinBrand::ModuleNamespaceObject, ValueShape::Module),
    (BuiltinBrand::BoxedPrimitive, ValueShape::Boxed),
];

/// The first of `table`'s brands `value` carries.
fn branded<S: Copy>(
    c: &mut Context<'_>,
    value: RootId,
    table: &[(BuiltinBrand, S)],
) -> Result<Option<S>, RootedError> {
    for &(brand, shape) in table {
        if c.has_builtin_brand_rooted(value, brand)? {
            return Ok(Some(shape));
        }
    }
    Ok(None)
}

/// The shape of a value `formatRaw` formats by its iteration
/// protocol (a null-prototype value or one with `Symbol.iterator`), or `None`. Runs before
/// the value's keys are read, as Node's probes do.
pub(super) fn classify_iterable(
    c: &mut Context<'_>,
    value: RootId,
    constructor: Option<&str>,
) -> Result<Option<IterableShape>, RootedError> {
    let iterator = primordial(c, "iterator")?;
    if constructor.is_some() && !c.has_property_rooted(value, iterator)? {
        return Ok(None);
    }
    if c.is_array_rooted(value)? {
        return Ok(Some(IterableShape::Array));
    }
    branded(c, value, &ITERABLE_BRANDS)
}

/// The shape of any other value. Runs after its keys are
/// read, since `isError` can reach guest code (a proxy's `getPrototypeOf`).
pub(super) fn classify_plain(
    c: &mut Context<'_>,
    value: RootId,
    constructor: Option<&str>,
) -> Result<ValueShape, RootedError> {
    if type_of(c, value) == ValueType::Function {
        return Ok(ValueShape::Function);
    }
    if constructor == Some("Object") {
        return Ok(ValueShape::Object);
    }
    if let Some(shape) = branded(c, value, &PLAIN_BRANDS_BEFORE_ERROR)? {
        return Ok(shape);
    }
    if is_error(c, value)? {
        return Ok(ValueShape::Error);
    }
    Ok(branded(c, value, &PLAIN_BRANDS_AFTER_ERROR)?.unwrap_or(ValueShape::Other))
}

/// `text` behind the prefix a constructor or tag adds where it differs from `fallback`'s own.
fn prefixed(constructor: Option<&str>, tag: &str, fallback: &str, text: String) -> String {
    let prefix = prefix(constructor, tag, fallback, "");
    if prefix.len() == fallback.len() + 1 && prefix.starts_with(fallback) {
        text
    } else {
        format!("{prefix}{text}")
    }
}

impl Inspector {
    fn open_array(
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

    fn open_collection(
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

    fn open_typed_array(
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

    fn open_iterator(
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

    fn open_function(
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

    fn open_object(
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

    fn open_regexp(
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

    fn open_date(
        &mut self,
        c: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        let valid = match c.builtin_data_rooted(probe.value)? {
            Some(BuiltinData::Primitive { value: time, .. }) => {
                number_of(c, time).is_some_and(|time| !time.is_nan())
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

    fn open_error(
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

    fn open_array_buffer(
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

    fn open_data_view(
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

    fn open_promise(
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

    fn open_weak(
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

    fn open_module(
        &mut self,
        _: &mut Context<'_>,
        probe: &Probe<'_>,
        _: ValueShape,
        keys: Vec<RootId>,
    ) -> Result<Opened, RootedError> {
        Ok(Opened::Body(Body::object(keys, probe.braces("Module"))))
    }

    fn open_boxed(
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

    fn open_other(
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
