//! `Headers` (undici's `lib/web/fetch/headers.js`): a header list keyed by lowercase name
//! in insertion order, each entry the name as first given and its combined value, with
//! `set-cookie` values also kept apart; iteration is sorted and lowercase.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::{iterator_class, private_slot, required, type_error, usv_or_byte_string, Slot};
use crate::modules::host_members::{current, members};
use crate::modules::js::{arg, get, is_nullish, is_undefined, put, Context, Outcome};
use crate::modules::webstreams_shared_vm::{
    custom_inspect, install, num, put_num, record, ClassMember,
};
use quench_runtime::{RootId, RootedError};

#[path = "headers/init.rs"]
mod init;
#[path = "headers/operations.rs"]
mod operations;

pub(crate) use init::fill;
use init::NOT_CONVERTIBLE;
use operations::{
    append_or_set, construct, delete, for_each, get_or_has, get_set_cookie, inspect, iterator,
    iterator_next,
};

members!(
    Member,
    "fetchHeaders",
    [
        Construct,
        Append,
        Delete,
        Get,
        Has,
        Set,
        GetSetCookie,
        Keys,
        Values,
        Entries,
        ForEach,
        Inspect,
        IteratorNext,
    ]
);

/// Who may change a header list (`guard`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guard {
    None,
    Request,
    Response,
    Immutable,
}

/// The guard each stored `guard` discriminant names, in `Guard` declaration order.
const GUARDS: [Guard; 4] = [Guard::None, Guard::Request, Guard::Response, Guard::Immutable];

/// A header list's fields.
mod field {
    pub(super) const GUARD: &str = "guard";
    pub(super) const MAP: &str = "map";
    pub(super) const COOKIES: &str = "cookies";
    pub(super) const SORTED: &str = "sorted";
    pub(crate) use crate::modules::keys::INDEX;
    pub(crate) use crate::modules::keys::KIND;
    pub(crate) use crate::modules::keys::NAME;
    pub(crate) use crate::modules::keys::TARGET;
    pub(crate) use crate::modules::keys::VALUE;
}
use field::*;

/// The header list's map keys: the lowercase name behind a prefix, so no name is an
/// array index (which property order would sort first).
const KEY_PREFIX: &str = "h:";
pub(crate) use crate::modules::keys::SET_COOKIE;
/// What joins the values of a repeated header.
const VALUE_SEPARATOR: &str = ", ";
use crate::modules::fetch_shared_vm::form_data::KEYS;
use crate::modules::fetch_shared_vm::form_data::VALUES;
const ENTRIES: f64 = 2.0;
/// A name and a value: the arguments of `append` and `set`, and the length of a HeadersInit
/// pair.
const NAME_VALUE_PAIR: usize = 2;
/// The HTTP whitespace a header value is trimmed of.
const HTTP_WHITESPACE: [char; 4] = ['\t', '\n', '\r', ' '];

const MEMBERS: [ClassMember<Member>; 10] = [
    ClassMember::Method("append", Member::Append, 2),
    ClassMember::Method("delete", Member::Delete, 1),
    ClassMember::Method("get", Member::Get, 1),
    ClassMember::Method("has", Member::Has, 1),
    ClassMember::Method("set", Member::Set, 2),
    ClassMember::Method("getSetCookie", Member::GetSetCookie, 0),
    ClassMember::Method("keys", Member::Keys, 0),
    ClassMember::Method("values", Member::Values, 0),
    ClassMember::Method("entries", Member::Entries, 0),
    ClassMember::Method("forEach", Member::ForEach, 1),
];

pub(super) fn build(c: &mut Context<'_>, table: RootId) -> Result<RootId, RootedError> {
    let class = super::class(c, Member::Construct, "Headers", 0, Member::Inspect)?;
    let prototype = get(c, class, "prototype")?;
    install(c, prototype, &MEMBERS)?;
    let entries = get(c, prototype, "entries")?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator = get(c, symbol, "iterator")?;
    define_data(c, prototype, &[(Key::Rooted(iterator), entries)], Attrs::HIDDEN)?;
    let iterator_prototype = iterator_class(c, Member::IteratorNext, "Headers Iterator")?;
    put(c, table, super::table::HEADERS_ITERATOR, iterator_prototype)?;
    Ok(class)
}

fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

fn normalize(value: &str) -> &str {
    value.trim_matches(&HTTP_WHITESPACE[..])
}

fn is_valid_value(value: &str) -> bool {
    !value.contains(['\0', '\r', '\n'])
}

/// A new header list with `guard`, as a Headers object and its slots.
pub(crate) fn create(c: &mut Context<'_>, guard: Guard) -> Result<(RootId, RootId), RootedError> {
    let classes = super::classes(c)?;
    let class = get(c, classes, "Headers")?;
    let prototype = get(c, class, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let state = initialize(c, object, guard)?;
    Ok((object, state))
}

fn initialize(c: &mut Context<'_>, object: RootId, guard: Guard) -> Outcome {
    let map = c.null_object_rooted()?;
    let cookies = c.array_rooted(&[])?;
    let state = record(c, &[MAP, COOKIES], &[map, cookies])?;
    put_num(c, state, GUARD, guard as usize as f64)?;
    private_slot::write(c, object, Slot::Headers, state)?;
    Ok(state)
}

pub(crate) fn set_guard(
    c: &mut Context<'_>,
    state: RootId,
    guard: Guard,
) -> Result<(), RootedError> {
    put_num(c, state, GUARD, guard as usize as f64)
}

pub(crate) fn guard_of(c: &mut Context<'_>, state: RootId) -> Result<Guard, RootedError> {
    let index = usize::from(num(c, state, GUARD)? as u8);
    Ok(GUARDS.get(index).copied().unwrap_or(Guard::Immutable))
}

pub(crate) fn slots(c: &mut Context<'_>, object: RootId) -> Outcome {
    match private_slot::read(c, object, Slot::Headers)? {
        Some(state) => Ok(state),
        None => Err(super::illegal_invocation(c)),
    }
}

fn invalidate(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    let undefined = c.undefined();
    put(c, state, SORTED, undefined)
}

fn entry(c: &mut Context<'_>, state: RootId, lower: &str) -> Result<Option<RootId>, RootedError> {
    let map = get(c, state, MAP)?;
    let value = get(c, map, &format!("{KEY_PREFIX}{lower}"))?;
    Ok((!is_undefined(c, value)).then_some(value))
}

/// The validated `(name, value)` of an operation named `operation`.
fn checked(
    c: &mut Context<'_>,
    operation: &str,
    name: RootId,
    value: Option<RootId>,
) -> Result<(String, Option<String>), RootedError> {
    let name = usv_or_byte_string(c, name)?;
    let value = match value {
        Some(value) => Some(normalize(&usv_or_byte_string(c, value)?).to_owned()),
        None => None,
    };
    if !is_token(&name) {
        return Err(type_error(
            c,
            &format!("{operation}: \"{name}\" is an invalid header name."),
        ));
    }
    if let Some(value) = &value {
        if !is_valid_value(value) {
            return Err(type_error(
                c,
                &format!("{operation}: \"{value}\" is an invalid header value."),
            ));
        }
    }
    Ok((name, value))
}

fn require_mutable(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if guard_of(c, state)? == Guard::Immutable {
        return Err(type_error(c, "immutable"));
    }
    Ok(())
}

/// `append(name, value)` on a validated pair.
pub(crate) fn append_raw(
    c: &mut Context<'_>,
    state: RootId,
    name: &str,
    value: &str,
) -> Result<(), RootedError> {
    let lower = name.to_ascii_lowercase();
    if let Some(existing) = entry(c, state, &lower)? {
        let previous = get(c, existing, VALUE)?;
        let previous = c.to_string(previous)?;
        let combined = c.string_rooted(&format!("{previous}{VALUE_SEPARATOR}{value}"));
        put(c, existing, VALUE, combined)?;
    } else {
        let name_value = c.string_rooted(name);
        let value_value = c.string_rooted(value);
        let created = record(c, &[NAME, VALUE], &[name_value, value_value])?;
        let map = get(c, state, MAP)?;
        put(c, map, &format!("{KEY_PREFIX}{lower}"), created)?;
    }
    if lower == SET_COOKIE {
        let cookies = get(c, state, COOKIES)?;
        let mut values = c.array_like_values_rooted(cookies)?;
        values.push(c.string_rooted(value));
        let cookies = c.array_rooted(&values)?;
        put(c, state, COOKIES, cookies)?;
    }
    invalidate(c, state)
}

/// `set(name, value)` on a validated pair.
pub(crate) fn set_raw(
    c: &mut Context<'_>,
    state: RootId,
    name: &str,
    value: &str,
) -> Result<(), RootedError> {
    let lower = name.to_ascii_lowercase();
    delete_raw(c, state, &lower)?;
    let name_value = c.string_rooted(name);
    let value_value = c.string_rooted(value);
    let created = record(c, &[NAME, VALUE], &[name_value, value_value])?;
    let map = get(c, state, MAP)?;
    put(c, map, &format!("{KEY_PREFIX}{lower}"), created)?;
    if lower == SET_COOKIE {
        let cookie = c.string_rooted(value);
        let cookies = c.array_rooted(&[cookie])?;
        put(c, state, COOKIES, cookies)?;
    }
    invalidate(c, state)
}

pub(crate) fn delete_raw(
    c: &mut Context<'_>,
    state: RootId,
    lower: &str,
) -> Result<(), RootedError> {
    let map = get(c, state, MAP)?;
    let key = c.string_rooted(&format!("{KEY_PREFIX}{lower}"));
    c.delete_property_rooted(map, key)?;
    if lower == SET_COOKIE {
        let cookies = c.array_rooted(&[])?;
        put(c, state, COOKIES, cookies)?;
    }
    invalidate(c, state)
}

/// The combined value of `name`, if present.
pub(crate) fn get_raw(
    c: &mut Context<'_>,
    state: RootId,
    name: &str,
) -> Result<Option<String>, RootedError> {
    let Some(existing) = entry(c, state, &name.to_ascii_lowercase())? else {
        return Ok(None);
    };
    let value = get(c, existing, VALUE)?;
    Ok(Some(c.to_string(value)?))
}

/// The list in insertion order: each name as first given and its combined value.
pub(crate) fn raw_entries(
    c: &mut Context<'_>,
    state: RootId,
) -> Result<Vec<(String, String)>, RootedError> {
    let map = get(c, state, MAP)?;
    let mut entries = Vec::new();
    for key in c.own_keys_rooted(map)? {
        let existing = c.get_property_rooted(map, key)?;
        let name = get(c, existing, NAME)?;
        let value = get(c, existing, VALUE)?;
        entries.push((c.to_string(name)?, c.to_string(value)?));
    }
    Ok(entries)
}

/// The sort-and-combine of the list: lowercase names in order, `set-cookie` values apart.
fn sorted(c: &mut Context<'_>, state: RootId) -> Result<Vec<(String, String)>, RootedError> {
    let mut entries: Vec<(String, String)> = raw_entries(c, state)?
        .into_iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), value))
        .collect();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let cookies = get(c, state, COOKIES)?;
    let cookies = c.array_like_values_rooted(cookies)?;
    let mut result = Vec::with_capacity(entries.len() + cookies.len());
    for (name, value) in entries {
        if name == SET_COOKIE {
            for &cookie in &cookies {
                result.push((name.clone(), c.to_string(cookie)?));
            }
        } else {
            result.push((name, value));
        }
    }
    Ok(result)
}

/// The sorted list as `[name, value]` arrays, cached until the list changes.
fn sorted_pairs(c: &mut Context<'_>, state: RootId) -> Outcome {
    let cached = get(c, state, SORTED)?;
    if !is_undefined(c, cached) {
        return Ok(cached);
    }
    let mut pairs = Vec::new();
    for (name, value) in sorted(c, state)? {
        let name = c.string_rooted(&name);
        let value = c.string_rooted(&value);
        pairs.push(c.array_rooted(&[name, value])?);
    }
    let pairs = c.array_rooted(&pairs)?;
    put(c, state, SORTED, pairs)?;
    Ok(pairs)
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct => construct(c, this, args),
        Member::Append | Member::Set => append_or_set(c, this, args, member),
        Member::Delete => delete(c, this, args),
        Member::Get | Member::Has => get_or_has(c, this, args, member),
        Member::GetSetCookie => get_set_cookie(c, this),
        Member::Keys | Member::Values | Member::Entries => {
            iterator(c, this, iteration_kind(member))
        }
        Member::ForEach => for_each(c, this, args),
        Member::Inspect => inspect(c, this, args),
        Member::IteratorNext => iterator_next(c, this),
    }
}

/// The kind a Headers iterator yields: keys, values, or entries for any other member.
fn iteration_kind(member: Member) -> f64 {
    match member {
        Member::Keys => KEYS,
        Member::Values => VALUES,
        Member::Construct
        | Member::Append
        | Member::Delete
        | Member::Get
        | Member::Has
        | Member::Set
        | Member::GetSetCookie
        | Member::Entries
        | Member::ForEach
        | Member::Inspect
        | Member::IteratorNext => ENTRIES,
    }
}
