//! `formatRaw`'s shapes: what a value prints as, decided once by probing its brands in
//! Node's order, and each shape's opening (its base text, braces and entry formatter), one
//! table entry per shape.

#[path = "shape/iterable_open.rs"]
mod iterable_open;
#[path = "shape/plain_open.rs"]
mod plain_open;

use super::{
    array_length, call_primordial, function_base, get, is_error, iterator_braces, number_option,
    prefix, primitive_text, primordial, type_of, typed_array_name, Context, Extras, Formatter,
    Inspector,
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
