//! The WHATWG `URL` and `URLSearchParams` classes (lib/internal/url.js) in Rust over the
//! `url` crate. A URL keeps its serialization in a private slot; a search-params object
//! keeps its name/value list (alternating strings) and the URL it belongs to.
use super::private_slots as slots;
use crate::modules::js::{arg, get, node_state, Context};
use crate::modules::node_errors_shared_vm::codes::Code;
use quench_runtime::{RootId, RootedError, ValueType};
use url::Url;

#[path = "url_whatwg_shared_vm/intrinsics.rs"]
mod intrinsics;
#[path = "url_whatwg_shared_vm/params.rs"]
mod params;
#[path = "url_whatwg_shared_vm/params_iter.rs"]
mod params_iter;

pub(crate) use intrinsics::classes;
pub(crate) use params::{
    append, construct_params, delete, for_each, get_all, get_value, has, is_search_params,
    params_to_string, set, size, sort,
};
use params::{parse_pairs, refresh_query, store_pairs};
pub(crate) use params_iter::{
    entries, iterator_inspect, iterator_next, keys, params_inspect, values,
};

/// The private slots (`private_slots`) and the cached classes.
const HREF_SLOT: &str = "\0node/url/href";
const PARAMS_SLOT: &str = "\0node/url/searchParams";
const LIST_SLOT: &str = "\0node/url/list";
const OWNER_SLOT: &str = "\0node/url/owner";
const ITERATOR_SLOT: &str = "\0node/url/iterator";
const URL_CLASS: &str = "\0node/url/URL";
const PARAMS_CLASS: &str = "\0node/url/URLSearchParams";
const ITERATOR_PROTOTYPE: &str = "\0node/url/iteratorPrototype";
/// The href a searchParams change left behind, whose query the list rebuilds on the next read;
/// the href slot holds `undefined` meanwhile, so a read that finds a string there reads it as is.
const QUERY_STALE_SLOT: &str = "\0node/url/queryStale";

/// The URL accessors, in Node's prototype order, with whether each has a setter.
#[derive(Clone, Copy, PartialEq)]
enum Component {
    Href,
    Origin,
    Protocol,
    Username,
    Password,
    Host,
    Hostname,
    Port,
    Pathname,
    Search,
    SearchParams,
    Hash,
}

const COMPONENTS: &[(&str, Component, bool)] = &[
    ("href", Component::Href, true),
    ("origin", Component::Origin, false),
    ("protocol", Component::Protocol, true),
    ("username", Component::Username, true),
    ("password", Component::Password, true),
    ("host", Component::Host, true),
    ("hostname", Component::Hostname, true),
    ("port", Component::Port, true),
    ("pathname", Component::Pathname, true),
    ("search", Component::Search, true),
    ("searchParams", Component::SearchParams, false),
    ("hash", Component::Hash, true),
];

type Pairs = Vec<(String, String)>;

/// The elements of one query pair: its name, then its value.
const NAME_VALUE: usize = 2;

fn cached(c: &mut Context<'_>, key: &str) -> Option<RootId> {
    node_state(c).borrow().apis.builtin_cache.get(key).copied()
}

fn cache(c: &mut Context<'_>, key: &str, value: RootId) -> Result<RootId, RootedError> {
    let value = c.retain(value)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.to_owned(), value);
    Ok(value)
}

use crate::modules::util_shared_vm::type_of_value as type_of;

/// `StringPrototypeToWellFormed(`${value}`)`.
pub(crate) fn usv_string(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let units = c.to_string_code_units(value)?;
    Ok(String::from_utf16_lossy(&units))
}

pub(crate) fn coded_type_error(
    c: &mut Context<'_>,
    message: &str,
    code: Code,
) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted(message)?;
    super::node_errors_shared_vm::decorate_type_error(c, error, code)?;
    Ok(c.throw(error))
}

/// `ERR_INVALID_URL` with the input and, when given, the base.
pub(crate) fn invalid_url(
    c: &mut Context<'_>,
    input: &str,
    base: Option<&str>,
) -> Result<RootedError, RootedError> {
    let error = c.type_error_rooted("Invalid URL")?;
    super::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::INVALID_URL,
    )?;
    let input = c.string_rooted(input);
    c.assign_named_property_rooted(error, "input", input)?;
    if let Some(base) = base {
        let base = c.string_rooted(base);
        c.assign_named_property_rooted(error, "base", base)?;
    }
    Ok(c.throw(error))
}

fn missing_args(c: &mut Context<'_>, names: &[&str]) -> Result<RootedError, RootedError> {
    let quoted = names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>();
    let (list, verb) = match quoted.as_slice() {
        [one] => (one.clone(), "argument"),
        [first, second] => (format!("{first} and {second}"), "arguments"),
        _ => (quoted.join(", "), "arguments"),
    };
    coded_type_error(
        c,
        &format!("The {list} {verb} must be specified"),
        crate::modules::codes::MISSING_ARGS,
    )
}

/// The URL `input` names against `base`; `None` when either does not parse.
fn parse(input: &str, base: Option<&str>) -> Result<Url, bool> {
    let base = match base {
        Some(base) => Some(Url::parse(base).map_err(|_| true)?),
        None => None,
    };
    Url::options()
        .base_url(base.as_ref())
        .parse(input)
        .map_err(|_| false)
}

/// A new URL object for `url`, as `new URL(href)` makes it.
pub(crate) fn url_object(c: &mut Context<'_>, url: &Url) -> Result<RootId, RootedError> {
    let (class, _) = classes(c)?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let href = c.string_rooted(url.as_str());
    slots::write(c, object, HREF_SLOT, href)?;
    Ok(object)
}

/// `new URL(input, base)`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "URL", None)?;
    if args.is_empty() {
        return Err(missing_args(c, &["url"])?);
    }
    let input = usv_string(c, args[0])?;
    let base = match args
        .get(1)
        .copied()
        .filter(|base| type_of(c, *base) != ValueType::Undefined)
    {
        Some(base) => Some(usv_string(c, base)?),
        None => None,
    };
    let url = match parse(&input, base.as_deref()) {
        Ok(url) => url,
        Err(_) => return Err(invalid_url(c, &input, base.as_deref())?),
    };
    let href = c.string_rooted(url.as_str());
    slots::write(c, this, HREF_SLOT, href)?;
    Ok(this)
}

/// `URL.parse(input, base)`: the URL, or null.
pub(crate) fn parse_static(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args.is_empty() {
        return Err(missing_args(c, &["url"])?);
    }
    let input = usv_string(c, args[0])?;
    let base = match args
        .get(1)
        .copied()
        .filter(|base| type_of(c, *base) != ValueType::Undefined)
    {
        Some(base) => Some(usv_string(c, base)?),
        None => None,
    };
    match parse(&input, base.as_deref()) {
        Ok(url) => url_object(c, &url),
        Err(_) => Ok(c.null()),
    }
}

/// `URL.canParse(input, base)`.
pub(crate) fn can_parse(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args.is_empty() {
        return Err(missing_args(c, &["url"])?);
    }
    let input = usv_string(c, args[0])?;
    let base = match args
        .get(1)
        .copied()
        .filter(|base| type_of(c, *base) != ValueType::Undefined)
    {
        Some(base) => Some(usv_string(c, base)?),
        None => None,
    };
    let parsed = parse(&input, base.as_deref()).is_ok();
    Ok(c.boolean(parsed))
}

/// The parsed URL of a URL object; the receiver check of Node's private fields. A query its
/// searchParams changed is rebuilt here, on the first read after the change.
fn this_url(c: &mut Context<'_>, this: RootId) -> Result<Url, RootedError> {
    let Some(href) = slots::read(c, this, HREF_SLOT)? else {
        let error = c.type_error_rooted("Receiver must be an instance of class URL")?;
        return Err(c.throw(error));
    };
    if crate::modules::js::is_string(c, href) {
        return parse_href(c, href);
    }
    refresh_query(c, this)
}

/// The URL a serialization names; it always reparses.
fn parse_href(c: &mut Context<'_>, href: RootId) -> Result<Url, RootedError> {
    let href = c.to_string(href)?;
    Url::parse(&href).map_err(|_| RootedError::host("a URL's serialization reparses"))
}

/// Stores a URL's new serialization and refreshes its search params from its query.
fn update(c: &mut Context<'_>, this: RootId, url: &Url) -> Result<(), RootedError> {
    let href = c.string_rooted(url.as_str());
    slots::write(c, this, HREF_SLOT, href)?;
    if let Some(params) = slots::read(c, this, PARAMS_SLOT)? {
        let pairs = url.query().map(parse_pairs).unwrap_or_default();
        store_pairs(c, params, &pairs)?;
    }
    Ok(())
}

pub(crate) fn to_string(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let url = this_url(c, this)?;
    Ok(c.string_rooted(url.as_str()))
}

fn component_of(c: &mut Context<'_>) -> Result<Component, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    COMPONENTS
        .get(index)
        .map(|entry| entry.1)
        .ok_or_else(|| RootedError::host("URL component index out of range"))
}

fn component_text(url: &Url, component: Component) -> String {
    match component {
        Component::Href => url.as_str().to_owned(),
        Component::Origin => url.origin().ascii_serialization(),
        Component::SearchParams => String::new(),
        Component::Protocol
        | Component::Username
        | Component::Password
        | Component::Host
        | Component::Hostname
        | Component::Port
        | Component::Pathname
        | Component::Search
        | Component::Hash => quirks_text(url, component).to_owned(),
    }
}

/// The text of a component the `url` crate's WHATWG quirks accessors read; the hash is the
/// last of them.
fn quirks_text(url: &Url, component: Component) -> &str {
    use url::quirks;
    match component {
        Component::Protocol => quirks::protocol(url),
        Component::Username => quirks::username(url),
        Component::Password => quirks::password(url),
        Component::Host => quirks::host(url),
        Component::Hostname => quirks::hostname(url),
        Component::Port => quirks::port(url),
        Component::Pathname => quirks::pathname(url),
        Component::Search => quirks::search(url),
        Component::Href
        | Component::Origin
        | Component::SearchParams
        | Component::Hash => quirks::hash(url),
    }
}

/// A URL accessor's getter.
pub(crate) fn get_component(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let component = component_of(c)?;
    let url = this_url(c, this)?;
    if component == Component::SearchParams {
        return search_params(c, this, &url);
    }
    Ok(c.string_rooted(&component_text(&url, component)))
}

/// `url.searchParams`: one object per URL, made on first read.
fn search_params(c: &mut Context<'_>, this: RootId, url: &Url) -> Result<RootId, RootedError> {
    if let Some(params) = slots::read(c, this, PARAMS_SLOT)? {
        return Ok(params);
    }
    let (_, class) = classes(c)?;
    let prototype = get(c, class, "prototype")?;
    let params = c.object_rooted()?;
    c.set_prototype_rooted(params, prototype)?;
    let pairs = url.query().map(parse_pairs).unwrap_or_default();
    store_pairs(c, params, &pairs)?;
    slots::write(c, params, OWNER_SLOT, this)?;
    slots::write(c, this, PARAMS_SLOT, params)?;
    Ok(params)
}

/// A URL accessor's setter: the WHATWG setter, ignoring a rejected value; `href` throws.
pub(crate) fn set_component(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let component = component_of(c)?;
    let mut url = this_url(c, this)?;
    let value = arg(c, args, 0);
    let value = usv_string(c, value)?;
    if apply_setter(c, &mut url, component, &value)? {
        update(c, this, &url)?;
    }
    Ok(c.undefined())
}

/// Applies the setter of `component` to `url`; whether the value was accepted.
fn apply_setter(
    c: &mut Context<'_>,
    url: &mut Url,
    component: Component,
    value: &str,
) -> Result<bool, RootedError> {
    match component {
        Component::Href => replace_href(c, url, value),
        Component::Pathname | Component::Search | Component::Hash => {
            set_unchecked(url, component, value);
            Ok(true)
        }
        Component::Origin | Component::SearchParams => Ok(false),
        Component::Protocol
        | Component::Username
        | Component::Password
        | Component::Host
        | Component::Hostname
        | Component::Port => Ok(set_checked(url, component, value)),
    }
}

/// `href`'s setter replaces the whole URL; an unparsable value throws.
fn replace_href(c: &mut Context<'_>, url: &mut Url, value: &str) -> Result<bool, RootedError> {
    match Url::parse(value) {
        Ok(parsed) => {
            *url = parsed;
            Ok(true)
        }
        Err(_) => Err(invalid_url(c, value, None)?),
    }
}

/// The setters that accept any string: the path, query and fragment.
fn set_unchecked(url: &mut Url, component: Component, value: &str) {
    use url::quirks;
    match component {
        Component::Pathname => quirks::set_pathname(url, value),
        Component::Search => quirks::set_search(url, value),
        Component::Href
        | Component::Origin
        | Component::Protocol
        | Component::Username
        | Component::Password
        | Component::Host
        | Component::Hostname
        | Component::Port
        | Component::SearchParams
        | Component::Hash => quirks::set_hash(url, value),
    }
}

/// The setters that ignore a rejected value: the scheme and authority parts (the port last).
fn set_checked(url: &mut Url, component: Component, value: &str) -> bool {
    use url::quirks;
    let applied = match component {
        Component::Protocol => quirks::set_protocol(url, value),
        Component::Username => quirks::set_username(url, value),
        Component::Password => quirks::set_password(url, value),
        Component::Host => quirks::set_host(url, value),
        Component::Hostname => quirks::set_hostname(url, value),
        Component::Href
        | Component::Origin
        | Component::Port
        | Component::Pathname
        | Component::Search
        | Component::SearchParams
        | Component::Hash => quirks::set_port(url, value),
    };
    applied.is_ok()
}

/// `url[util.inspect.custom](depth, opts)`.
pub(crate) fn inspect(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let depth = arg(c, args, 0);
    if depth_exhausted(c, depth) {
        return Ok(this);
    }
    let options = arg(c, args, 1);
    let url = this_url(c, this)?;
    let object = c.object_rooted()?;
    for &(name, component, _) in COMPONENTS {
        let value = if component == Component::SearchParams {
            search_params(c, this, &url)?
        } else {
            c.string_rooted(&component_text(&url, component))
        };
        c.assign_named_property_rooted(object, name, value)?;
    }
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[object, options])?;
    let name = constructor_name(c, this, "URL")?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("{name} {text}")))
}

/// Whether a `util.inspect` depth is past its limit (below zero).
fn depth_exhausted(c: &mut Context<'_>, depth: RootId) -> bool {
    c.rooted_value(depth)
        .and_then(|value| value.as_number())
        .is_some_and(|depth| depth < 0.0)
}

fn constructor_name(
    c: &mut Context<'_>,
    this: RootId,
    fallback: &str,
) -> Result<String, RootedError> {
    let constructor = get(c, this, "constructor")?;
    if !c.is_callable_rooted(constructor)? {
        return Ok(fallback.to_owned());
    }
    let name = get(c, constructor, "name")?;
    c.to_string(name)
}
