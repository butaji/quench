//! Objects by kind in deep equality (`objectComparisonStart`): the constructor or prototype
//! identity of strict mode, then the kinds whose own contents decide before the keys do.
use super::*;

/// The kinds tested first, in Node's order. Their checks decide the pair, and the keys
/// follow when they pass.
#[derive(Clone, Copy)]
enum Leading {
    Date,
    RegExp,
    TypedArray,
    Set,
    Map,
    ArrayBuffer,
    Error,
    Boxed,
}

const LEADING: [Leading; 8] = [
    Leading::Date,
    Leading::RegExp,
    Leading::TypedArray,
    Leading::Set,
    Leading::Map,
    Leading::ArrayBuffer,
    Leading::Error,
    Leading::Boxed,
];

/// The kinds tested once `left` is no leading kind and `right` is no kind that `left` cannot
/// match. A weak collection is never equal to anything.
#[derive(Clone, Copy)]
enum Trailing {
    Url,
    KeyObject,
    CryptoKey,
    WeakMap,
    WeakSet,
}

const TRAILING: [Trailing; 5] = [
    Trailing::Url,
    Trailing::KeyObject,
    Trailing::CryptoKey,
    Trailing::WeakMap,
    Trailing::WeakSet,
];

impl Leading {
    fn matches(self, c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
        match self {
            Self::Date => brand(c, value, BuiltinBrand::Date),
            Self::RegExp => brand(c, value, BuiltinBrand::RegExp),
            Self::TypedArray => brand(c, value, BuiltinBrand::ArrayBufferView),
            Self::Set => brand(c, value, BuiltinBrand::Set),
            Self::Map => brand(c, value, BuiltinBrand::Map),
            Self::ArrayBuffer => brand(c, value, BuiltinBrand::AnyArrayBuffer),
            Self::Error => is_error(c, value),
            Self::Boxed => brand(c, value, BuiltinBrand::BoxedPrimitive),
        }
    }
}

impl Trailing {
    fn matches(self, c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
        match self {
            Self::Url => is_url(c, value),
            Self::KeyObject => {
                crate::modules::util_module_shared_vm::is_key_class(c, value, "KeyObject")
            }
            Self::CryptoKey => {
                crate::modules::util_module_shared_vm::is_key_class(c, value, "CryptoKey")
            }
            Self::WeakMap => brand(c, value, BuiltinBrand::WeakMap),
            Self::WeakSet => brand(c, value, BuiltinBrand::WeakSet),
        }
    }
}

/// The first kind in `kinds` that `holds` accepts.
fn first_kind<K: Copy>(
    kinds: &[K],
    mut holds: impl FnMut(K) -> Result<bool, RootedError>,
) -> Result<Option<K>, RootedError> {
    for &kind in kinds {
        if holds(kind)? {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

/// The outcome of a kind's own checks: `None` when they pass and the keys decide.
fn keys_decide(checks_pass: bool) -> Option<bool> {
    if checks_pass {
        None
    } else {
        Some(false)
    }
}

/// Whether two objects share a constructor identity (Strict mode): `left`'s constructor is
/// compared when it is well known or not an own property, else the prototypes are.
fn same_constructor_or_prototype(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<bool, RootedError> {
    let constructor = get(c, left, "constructor")?;
    if constructor_is_compared(c, left, constructor)? {
        let other = get(c, right, "constructor")?;
        return c.strict_equal_rooted(constructor, other);
    }
    let left_prototype = c.prototype_rooted(left)?;
    let right_prototype = c.prototype_rooted(right)?;
    c.strict_equal_rooted(left_prototype, right_prototype)
}

fn constructor_is_compared(
    c: &mut Context<'_>,
    left: RootId,
    constructor: RootId,
) -> Result<bool, RootedError> {
    if is_well_known_constructor(c, constructor)? {
        return Ok(true);
    }
    if is_undefined(c, constructor) {
        return Ok(false);
    }
    let constructor_key = c.string_rooted("constructor");
    Ok(!has_own(c, left, constructor_key)?)
}

/// Two Dates are equal when their times are strictly equal.
fn same_date(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    if !brand(c, right, BuiltinBrand::Date)? {
        return Ok(Some(false));
    }
    let (
        Some(BuiltinData::Primitive {
            value: left_time, ..
        }),
        Some(BuiltinData::Primitive {
            value: right_time, ..
        }),
    ) = (c.builtin_data_rooted(left)?, c.builtin_data_rooted(right)?)
    else {
        return Ok(Some(false));
    };
    Ok(keys_decide(c.strict_equal_rooted(left_time, right_time)?))
}

/// Two RegExps: `source`, `flags` and `lastIndex` strictly equal.
fn same_regexp(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    if !brand(c, right, BuiltinBrand::RegExp)? {
        return Ok(Some(false));
    }
    for name in ["source", "flags", "lastIndex"] {
        let left_value = get(c, left, name)?;
        let right_value = get(c, right, name)?;
        if !c.strict_equal_rooted(left_value, right_value)? {
            return Ok(Some(false));
        }
    }
    Ok(None)
}

/// Two ArrayBuffers: the same bytes, or in partial mode `right`'s bytes occur in `left`'s.
fn same_array_buffer(
    c: &mut Context<'_>,
    partial: bool,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    if !brand(c, right, BuiltinBrand::AnyArrayBuffer)? {
        return Ok(Some(false));
    }
    let (_, left_bytes) = binary(c, left)?;
    let (_, right_bytes) = binary(c, right)?;
    let similar = if partial && left_bytes.len() != right_bytes.len() {
        is_partial_bytes(&left_bytes, &right_bytes)
    } else {
        left_bytes == right_bytes
    };
    Ok(keys_decide(similar))
}

/// Two boxed primitives of the same class with equal contents.
fn same_boxed(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    Ok(keys_decide(equal_boxed(c, left, right)?))
}

/// Two URLs: their `href`s are strictly equal.
fn same_url(c: &mut Context<'_>, left: RootId, right: RootId) -> Result<Option<bool>, RootedError> {
    if !is_url(c, right)? {
        return Ok(Some(false));
    }
    let left_href = get(c, left, "href")?;
    let right_href = get(c, right, "href")?;
    Ok(keys_decide(c.strict_equal_rooted(left_href, right_href)?))
}

/// Two KeyObjects: `left.equals(right)`.
fn same_key_object(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
) -> Result<Option<bool>, RootedError> {
    if !crate::modules::util_module_shared_vm::is_key_class(c, right, "KeyObject")? {
        return Ok(Some(false));
    }
    let equals = get(c, left, "equals")?;
    let same = c.call_rooted(equals, left, &[right])?;
    Ok(keys_decide(c.truthy_rooted(same)?))
}

/// The crypto module's KeyObject class, through which a CryptoKey's key material is compared.
fn crypto_key_object(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    #[cfg(quench_openssl_provider)]
    let key_object =
        crate::modules::crypto_node::built_class(c, crate::modules::crypto_node::Class::KeyObject);
    #[cfg(not(quench_openssl_provider))]
    let key_object = None;
    key_object.ok_or_else(|| RootedError::host("a CryptoKey without the crypto module"))
}

impl Comparison {
    /// `objectComparisonStart`, for objects that are not arrays or plain objects by tag.
    pub(super) fn object_comparison_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let Some(tag) = self.shared_tag(c, left, right)? else {
            return Ok(false);
        };
        if c.is_array_rooted(left)? {
            return self.array_start(c, left, right);
        }
        if tag == "[object Object]" {
            return self.key_check(c, left, right, Iteration::None, None);
        }
        match self.kind_verdict(c, left, right)? {
            Some(answer) => Ok(answer),
            None => self.key_check(c, left, right, Iteration::None, None),
        }
    }

    /// The tag both objects share, once Strict mode also finds their constructors identical.
    fn shared_tag(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<String>, RootedError> {
        if self.mode == Mode::Strict && !same_constructor_or_prototype(c, left, right)? {
            return Ok(None);
        }
        let tag = object_tag(c, left)?;
        if tag != object_tag(c, right)? {
            return Ok(None);
        }
        Ok(Some(tag))
    }

    /// The verdict of the object kinds of `left` and `right`, or `None` when the keys decide.
    fn kind_verdict(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<bool>, RootedError> {
        if let Some(kind) = first_kind(&LEADING, |kind| kind.matches(c, left))? {
            return self.leading_start(c, left, right, kind);
        }
        if self.distinct_kind(c, right)? {
            return Ok(Some(false));
        }
        match first_kind(&TRAILING, |kind| kind.matches(c, left))? {
            Some(kind) => self.trailing_start(c, left, right, kind),
            None => Ok(None),
        }
    }

    /// `right` is one of the kinds `left`, an ordinary object, is not.
    fn distinct_kind(&mut self, c: &mut Context<'_>, right: RootId) -> Result<bool, RootedError> {
        if c.is_array_rooted(right)? {
            return Ok(true);
        }
        for kind in [
            BuiltinBrand::ArrayBufferView,
            BuiltinBrand::Set,
            BuiltinBrand::Map,
            BuiltinBrand::Date,
            BuiltinBrand::RegExp,
            BuiltinBrand::AnyArrayBuffer,
            BuiltinBrand::BoxedPrimitive,
        ] {
            if brand(c, right, kind)? {
                return Ok(true);
            }
        }
        is_error(c, right)
    }

    fn leading_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        kind: Leading,
    ) -> Result<Option<bool>, RootedError> {
        match kind {
            Leading::Date => same_date(c, left, right),
            Leading::RegExp => same_regexp(c, left, right),
            Leading::TypedArray => self.typed_array_start(c, left, right).map(Some),
            Leading::Set => self
                .collection_start(c, left, right, Iteration::Set, BuiltinBrand::Set)
                .map(Some),
            Leading::Map => self
                .collection_start(c, left, right, Iteration::Map, BuiltinBrand::Map)
                .map(Some),
            Leading::ArrayBuffer => same_array_buffer(c, self.mode == Mode::Partial, left, right),
            Leading::Error => self.same_error(c, left, right),
            Leading::Boxed => same_boxed(c, left, right),
        }
    }

    fn trailing_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        kind: Trailing,
    ) -> Result<Option<bool>, RootedError> {
        match kind {
            Trailing::Url => same_url(c, left, right),
            Trailing::KeyObject => same_key_object(c, left, right),
            Trailing::CryptoKey => self.same_crypto_key(c, left, right),
            Trailing::WeakMap | Trailing::WeakSet => Ok(Some(false)),
        }
    }

    /// Two typed arrays or DataViews: the same brand and similar bytes (loose mode compares
    /// floats by value), then the keys.
    fn typed_array_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let (left_kind, left_bytes) = binary(c, left)?;
        let (right_kind, right_bytes) = binary(c, right)?;
        if left_kind != right_kind {
            return Ok(false);
        }
        let float = [
            BuiltinBrand::Float16Array,
            BuiltinBrand::Float32Array,
            BuiltinBrand::Float64Array,
        ];
        let similar = if self.partial_length_differs(&left_bytes, &right_bytes) {
            is_partial_bytes(&left_bytes, &right_bytes)
        } else if self.mode == Mode::Loose && left_kind.is_some_and(|kind| float.contains(&kind)) {
            similar_float_arrays(c, left, right)?
        } else {
            left_bytes == right_bytes
        };
        if !similar {
            return Ok(false);
        }
        let Some(keys) = self.non_index_keys(c, left, right)? else {
            return Ok(false);
        };
        self.key_check(c, left, right, Iteration::None, Some(keys))
    }

    /// Two Errors: the same `message`, `name`, `cause` and `errors`.
    fn same_error(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<bool>, RootedError> {
        if !is_error(c, right)? {
            return Ok(Some(false));
        }
        for name in ["message", "name", "cause", "errors"] {
            if !self.enumerable_or_identical(c, left, right, name)? {
                return Ok(Some(false));
            }
        }
        Ok(keys_decide(self.cause_matches(c, left, right)?))
    }

    /// Whether `left` and `right` agree on an own `cause`; partial mode lets `left` have one
    /// that `right` lacks.
    fn cause_matches(
        &self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let cause = c.string_rooted("cause");
        let right_cause = has_own(c, right, cause)?;
        Ok(right_cause == has_own(c, left, cause)? || (self.mode == Mode::Partial && !right_cause))
    }

    /// Two CryptoKeys: their extractability, algorithms and usages, then their key material.
    fn same_crypto_key(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<bool>, RootedError> {
        if !crate::modules::util_module_shared_vm::is_key_class(c, right, "CryptoKey")? {
            return Ok(Some(false));
        }
        if !self.same_crypto_settings(c, left, right)? {
            return Ok(Some(false));
        }
        // Two CryptoKeys are the built crypto module's.
        let key_object = crypto_key_object(c)?;
        let from = get(c, key_object, "from")?;
        let left_key = c.call_rooted(from, key_object, &[left])?;
        let right_key = c.call_rooted(from, key_object, &[right])?;
        Ok(keys_decide(self.equal(c, left_key, right_key)?))
    }

    fn same_crypto_settings(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let left_extractable = get(c, left, "extractable")?;
        let right_extractable = get(c, right, "extractable")?;
        if !c.strict_equal_rooted(left_extractable, right_extractable)? {
            return Ok(false);
        }
        for name in ["algorithm", "usages"] {
            let left_value = get(c, left, name)?;
            let right_value = get(c, right, name)?;
            if !self.equal(c, left_value, right_value)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
