//! `FormData` (undici's `lib/web/fetch/formdata.js`): an ordered list of name/value
//! entries, each value a string or a File; and its `multipart/form-data` and
//! `application/x-www-form-urlencoded` forms.

use super::{iterator_class, private_slot, required, type_error, usv_string, Slot};
use crate::modules::blob_shared_vm;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::host_members::{current, members};
use crate::modules::js::{arg, get, is_undefined, put, Context, Outcome, THIRD_ARGUMENT};
use crate::modules::webstreams_shared_vm::{
    custom_inspect, install, num, put_num, record, ClassMember,
};
use quench_runtime::units::DECIMAL_RADIX;
use quench_runtime::{RootId, RootedError};

#[path = "form_data/operations.rs"]
mod operations;

use operations::{
    all_values, append_or_set, construct, delete, first_value, for_each, has_entry, inspect,
    iterator_next,
};

members!(
    Member,
    "fetchFormData",
    [
        Construct,
        Append,
        Delete,
        Get,
        GetAll,
        Has,
        Set,
        Keys,
        Values,
        Entries,
        ForEach,
        Inspect,
        IteratorNext,
    ]
);

/// A form's and an iterator's fields.
mod field {
    pub(super) const ENTRIES: &str = "entries";
    pub(crate) use crate::modules::keys::INDEX;
    pub(crate) use crate::modules::keys::KIND;
    pub(crate) use crate::modules::keys::TARGET;
}
use field::*;

/// What an iterator yields.
pub(crate) const KEYS: f64 = 0.0;
pub(crate) const VALUES: f64 = 1.0;
const ENTRY_PAIRS: f64 = 2.0;
/// The arguments of `append` and `set`: a name and a value.
const NAME_VALUE_ARGS: usize = 2;
/// The multipart boundary's prefix and the digits of its random suffix.
const BOUNDARY_PREFIX: &str = "----formdata-undici-0";
const BOUNDARY_DIGITS: usize = 11;
const DEFAULT_FILE_TYPE: &str = "application/octet-stream";
/// The two hyphens that open a multipart closing delimiter.
const DASHES: &[u8] = b"--";
/// The blank line that ends a part's header block.
const HEADER_END: &[u8] = b"\r\n\r\n";
pub(crate) use crate::modules::keys::CRLF;

const MEMBERS: [ClassMember<Member>; 10] = [
    ClassMember::Method("append", Member::Append, 2),
    ClassMember::Method("delete", Member::Delete, 1),
    ClassMember::Method("get", Member::Get, 1),
    ClassMember::Method("getAll", Member::GetAll, 1),
    ClassMember::Method("has", Member::Has, 1),
    ClassMember::Method("set", Member::Set, 2),
    ClassMember::Method("keys", Member::Keys, 0),
    ClassMember::Method("values", Member::Values, 0),
    ClassMember::Method("entries", Member::Entries, 0),
    ClassMember::Method("forEach", Member::ForEach, 1),
];

pub(super) fn build(c: &mut Context<'_>, table: RootId) -> Outcome {
    let class = super::class(c, Member::Construct, "FormData", 0, Member::Inspect)?;
    let prototype = get(c, class, "prototype")?;
    install(c, prototype, &MEMBERS)?;
    let entries = get(c, prototype, "entries")?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator = get(c, symbol, "iterator")?;
    define_data(
        c,
        prototype,
        &[(Key::Rooted(iterator), entries)],
        Attrs::HIDDEN,
    )?;
    let iterator_prototype = iterator_class(c, Member::IteratorNext, "FormData Iterator")?;
    put(
        c,
        table,
        super::table::FORM_DATA_ITERATOR,
        iterator_prototype,
    )?;
    Ok(class)
}

fn slots(c: &mut Context<'_>, object: RootId) -> Outcome {
    private_slot::read(c, object, Slot::FormData)?.ok_or_else(|| super::illegal_invocation_coded(c))
}

fn entries(c: &mut Context<'_>, state: RootId) -> Result<Vec<(RootId, RootId)>, RootedError> {
    let list = get(c, state, ENTRIES)?;
    let mut entries = Vec::new();
    for pair in c.array_like_values_rooted(list)? {
        entries.push((get(c, pair, "0")?, get(c, pair, "1")?));
    }
    Ok(entries)
}

fn set_entries(
    c: &mut Context<'_>,
    state: RootId,
    entries: &[(RootId, RootId)],
) -> Result<(), RootedError> {
    let mut pairs = Vec::with_capacity(entries.len());
    for &(name, value) in entries {
        pairs.push(c.array_rooted(&[name, value])?);
    }
    let list = c.array_rooted(&pairs)?;
    put(c, state, ENTRIES, list)
}

fn initialize(c: &mut Context<'_>, object: RootId) -> Outcome {
    let list = c.array_rooted(&[])?;
    let state = record(c, &[ENTRIES], &[list])?;
    private_slot::write(c, object, Slot::FormData, state)?;
    Ok(state)
}

/// A new, empty FormData object and its slots.
pub(crate) fn create(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let object = super::bare_instance(c, super::table::FORM_DATA)?;
    let state = initialize(c, object)?;
    Ok((object, state))
}

/// Appends a string or File entry.
pub(crate) fn append_entry(
    c: &mut Context<'_>,
    state: RootId,
    name: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let mut list = entries(c, state)?;
    list.push((name, value));
    set_entries(c, state, &list)
}

/// "Create an entry": the name and value as the form keeps them.
fn entry(
    c: &mut Context<'_>,
    operation: &str,
    args: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    let (name, value, filename) = (args[0], args[1], arg(c, args, THIRD_ARGUMENT));
    let is_blob = blob_shared_vm::is_blob(c, value)?;
    if args.len() > THIRD_ARGUMENT && !is_blob {
        return Err(type_error(
            c,
            &format!(
                "Failed to execute '{operation}' on 'FormData': parameter 2 is not of type 'Blob'"
            ),
        ));
    }
    let name = usv_string(c, name)?;
    let name = c.string_rooted(&name);
    let value = if is_blob {
        let filename = if is_undefined(c, filename) {
            None
        } else {
            Some(filename)
        };
        blob_shared_vm::as_file(c, value, filename)?
    } else {
        let text = usv_string(c, value)?;
        c.string_rooted(&text)
    };
    Ok((name, value))
}

fn same_name(c: &mut Context<'_>, left: RootId, right: &str) -> Result<bool, RootedError> {
    Ok(c.to_string(left)? == right)
}

fn iterator(c: &mut Context<'_>, this: RootId, kind: f64) -> Outcome {
    slots(c, this)?;
    let classes = super::classes(c)?;
    let prototype = get(c, classes, super::table::FORM_DATA_ITERATOR)?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let kind = c.number(kind);
    let index = c.number(0.0);
    let state = record(c, &[TARGET, KIND, INDEX], &[this, kind, index])?;
    private_slot::write(c, object, Slot::FormDataIterator, state)?;
    Ok(object)
}

/// The decimal digits of a random number below `10^BOUNDARY_DIGITS`.
fn random_digits() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or(0),
    );
    let limit = u64::from(DECIMAL_RADIX).pow(BOUNDARY_DIGITS as u32);
    format!(
        "{:0width$}",
        hasher.finish() % limit,
        width = BOUNDARY_DIGITS
    )
}

fn escape_name(text: &str) -> String {
    text.replace('\n', "%0A")
        .replace('\r', "%0D")
        .replace('"', "%22")
}

fn normalize_line_feeds(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', CRLF)
}

/// The form as a `multipart/form-data` body: its bytes and content type.
pub(crate) fn serialize(
    c: &mut Context<'_>,
    state: RootId,
) -> Result<(Vec<u8>, String), RootedError> {
    let boundary = format!("{BOUNDARY_PREFIX}{}", random_digits());
    let mut bytes = Vec::new();
    for (name, value) in entries(c, state)? {
        let name = escape_name(&normalize_line_feeds(&c.to_string(name)?));
        bytes.extend(
            format!("--{boundary}{CRLF}Content-Disposition: form-data; name=\"{name}\"")
                .into_bytes(),
        );
        if let Some(text) = c.string_text(value)? {
            bytes.extend(format!("{CRLF}{CRLF}{}{CRLF}", normalize_line_feeds(&text)).into_bytes());
        } else {
            let file_name = get(c, value, "name")?;
            let file_name = escape_name(&c.to_string(file_name)?);
            let kind = blob_shared_vm::type_of(c, value)?;
            let kind = if kind.is_empty() {
                DEFAULT_FILE_TYPE.to_owned()
            } else {
                kind
            };
            bytes.extend(
                format!("; filename=\"{file_name}\"{CRLF}Content-Type: {kind}{CRLF}{CRLF}")
                    .into_bytes(),
            );
            for chunk in blob_shared_vm::chunks(c, value)? {
                bytes.extend(chunk);
            }
            bytes.extend(CRLF.as_bytes());
        }
    }
    bytes.extend(format!("--{boundary}--{CRLF}").into_bytes());
    Ok((bytes, format!("multipart/form-data; boundary={boundary}")))
}

/// A FormData of `application/x-www-form-urlencoded` bytes.
pub(crate) fn parse_urlencoded(c: &mut Context<'_>, bytes: &[u8]) -> Outcome {
    let (object, state) = create(c)?;
    for (name, value) in url::form_urlencoded::parse(bytes) {
        let name = c.string_rooted(&name);
        let value = c.string_rooted(&value);
        append_entry(c, state, name, value)?;
    }
    Ok(object)
}

/// The value of parameter `name` in a header value such as a content type.
pub(crate) fn header_parameter(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|parameter| {
        let (key, value) = parameter.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().trim_matches('"').to_owned())
    })
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|index| index + from)
}

/// A FormData of a `multipart/form-data` body with `boundary`, or `None` when malformed.
pub(crate) fn parse_multipart(
    c: &mut Context<'_>,
    bytes: &[u8],
    boundary: &str,
) -> Result<Option<RootId>, RootedError> {
    let (object, state) = create(c)?;
    let delimiter = format!("--{boundary}").into_bytes();
    let Some(mut position) = find(bytes, &delimiter, 0) else {
        return Ok(None);
    };
    loop {
        position += delimiter.len();
        if bytes.get(position..position + DASHES.len()) == Some(DASHES) {
            return Ok(Some(object));
        }
        if bytes.get(position..position + CRLF.len()) != Some(CRLF.as_bytes()) {
            return Ok(None);
        }
        position += CRLF.len();
        let Some(next) = parse_part(c, state, bytes, &delimiter, position)? else {
            return Ok(None);
        };
        position = next;
    }
}

/// Appends the part that starts at `position` and returns where the next delimiter begins, or
/// `None` when the part is malformed.
fn parse_part(
    c: &mut Context<'_>,
    state: RootId,
    bytes: &[u8],
    delimiter: &[u8],
    position: usize,
) -> Result<Option<usize>, RootedError> {
    let Some(head_end) = find(bytes, HEADER_END, position) else {
        return Ok(None);
    };
    let head = String::from_utf8_lossy(&bytes[position..head_end]).into_owned();
    let body_start = head_end + HEADER_END.len();
    let mut closing = CRLF.as_bytes().to_vec();
    closing.extend(delimiter);
    let Some(body_end) = find(bytes, &closing, body_start) else {
        return Ok(None);
    };
    let (name, filename, kind) = part_head(&head);
    let Some(name) = name else { return Ok(None) };
    let name = c.string_rooted(&name);
    let value = part_value(c, &bytes[body_start..body_end], filename, &kind)?;
    append_entry(c, state, name, value)?;
    Ok(Some(body_end + CRLF.len()))
}

/// The name, file name and content type a part's head declares.
fn part_head(head: &str) -> (Option<String>, Option<String>, String) {
    let mut name = None;
    let mut filename = None;
    let mut kind = String::new();
    for line in head.split(CRLF) {
        let Some((header, value)) = line.split_once(':') else {
            continue;
        };
        if header.trim().eq_ignore_ascii_case("content-disposition") {
            name = header_parameter(value, "name");
            filename = header_parameter(value, "filename");
        } else if header.trim().eq_ignore_ascii_case("content-type") {
            value.trim().clone_into(&mut kind);
        }
    }
    (name, filename, kind)
}

/// A part's value: a File when it has a file name, else its text.
fn part_value(
    c: &mut Context<'_>,
    body: &[u8],
    filename: Option<String>,
    kind: &str,
) -> Result<RootId, RootedError> {
    match filename {
        Some(filename) => {
            let blob = blob_shared_vm::from_bytes(c, body.to_vec(), kind)?;
            let filename = c.string_rooted(&filename);
            blob_shared_vm::as_file(c, blob, Some(filename))
        }
        None => Ok(c.string_rooted(&String::from_utf8_lossy(body))),
    }
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct => construct(c, this, args),
        Member::Append
        | Member::Set
        | Member::Delete
        | Member::Get
        | Member::GetAll
        | Member::Has => entry_member(c, this, args, member),
        Member::Keys
        | Member::Values
        | Member::Entries
        | Member::ForEach
        | Member::Inspect
        | Member::IteratorNext => iteration_member(c, this, args, member),
    }
}

/// The members that read or write one entry, or test for it.
fn entry_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Append | Member::Set => append_or_set(c, this, args, member),
        Member::Delete => delete(c, this, args),
        Member::Get => first_value(c, this, args),
        Member::GetAll => all_values(c, this, args),
        Member::Has => has_entry(c, this, args),
        _ => unreachable!("a member of another family"),
    }
}

/// The members that walk the entries: the iterators, `forEach`, `inspect` and the iterator's own `next`.
fn iteration_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Keys => iterator(c, this, KEYS),
        Member::Values => iterator(c, this, VALUES),
        Member::Entries => iterator(c, this, ENTRY_PAIRS),
        Member::ForEach => for_each(c, this, args),
        Member::Inspect => inspect(c, this, args),
        Member::IteratorNext => iterator_next(c, this),
        _ => unreachable!("a member of another family"),
    }
}
