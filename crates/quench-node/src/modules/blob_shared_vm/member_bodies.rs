//! The `Blob` and `File` members: the dispatch from `Member` to each member's body.

use super::*;

/// The `args` a `File` constructor requires before its options: `fileBits` and `fileName`.
const FILE_REQUIRED_ARGS: usize = 2;
/// The position of a `File` constructor's options argument.
const FILE_OPTIONS_ARG: usize = 2;

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Member>(c)?.route() {
        BlobRoute::Construction(member) => construction_member(c, member, this, args),
        BlobRoute::Blob(member) => blob_member(c, member, this, args),
        BlobRoute::File(member) => file_member(c, member, this, args),
        BlobRoute::Stream(member) => stream_member(c, member, args),
        BlobRoute::ObjectUrl(member) => object_url_member(c, member, args),
    }
}

fn construction_member(
    c: &mut Context<'_>,
    member: ConstructionMember,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    match member {
        ConstructionMember::BlobConstruct => blob_construct(c, this, args),
        ConstructionMember::FileConstruct => file_construct(c, this, args),
    }
}

fn blob_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, BLOB, None)?;
    let (sources, options) = (arg(c, args, 0), arg(c, args, 1));
    construct_blob(c, this, sources, options)?;
    Ok(c.undefined())
}

fn file_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, FILE, None)?;
    if args.len() < FILE_REQUIRED_ARGS {
        return missing_arguments(
            c,
            "The \"fileBits\" and \"fileName\" arguments must be specified",
        );
    }
    let (bits, name, options) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, FILE_OPTIONS_ARG),
    );
    let state = construct_blob(c, this, bits, options)?;
    let modified = file_last_modified(c, options)?;
    let units = c.to_string_code_units(name)?;
    let name = c.string_rooted(&String::from_utf16_lossy(&units));
    put(c, state, NAME, name)?;
    put(c, state, LAST_MODIFIED, modified)?;
    web::put_flag(c, state, field::FILE, true)?;
    Ok(c.undefined())
}

/// A `File`'s `lastModified`: the options' value, else now, with NaN read as 0.
fn file_last_modified(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let modified = if is_nullish(c, options) {
        c.undefined()
    } else {
        get(c, options, LAST_MODIFIED)?
    };
    if is_undefined(c, modified) {
        return Ok(c.number(now()));
    }
    let value = c.to_number(modified)?;
    Ok(c.number(if value.is_nan() { 0.0 } else { value }))
}

/// The `TypeError` a member throws when a required argument is missing.
fn missing_arguments(c: &mut Context<'_>, message: &str) -> Outcome {
    let error = c.type_error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        c,
        error,
        crate::modules::codes::MISSING_ARGS,
    )?;
    Err(c.throw(error))
}

fn blob_member(c: &mut Context<'_>, member: BlobMember, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        BlobMember::Size | BlobMember::Type => blob_field(c, this, member),
        BlobMember::Slice => slice(c, this, args),
        BlobMember::ArrayBuffer => blob_array_buffer(c, this),
        BlobMember::Text => blob_text(c, this),
        BlobMember::Bytes => blob_bytes(c, this),
        BlobMember::Stream => blob_stream(c, this),
    }
}

/// A Blob's `size` or `type`.
fn blob_field(c: &mut Context<'_>, this: RootId, member: BlobMember) -> Outcome {
    let state = this_blob(c, this)?;
    get(
        c,
        state,
        if member == BlobMember::Size {
            LENGTH
        } else {
            TYPE
        },
    )
}

fn blob_array_buffer(c: &mut Context<'_>, this: RootId) -> Outcome {
    match slot(c, this)? {
        Some(state) => array_buffer(c, state),
        None => rejected_with(c, WebError::InvalidThis(BLOB)),
    }
}

fn blob_text(c: &mut Context<'_>, this: RootId) -> Outcome {
    match slot(c, this)? {
        Some(state) => {
            let buffer = array_buffer(c, state)?;
            web::upon(c, buffer, Some(Member::TextDecode), None, &[])
        }
        None => rejected_with(c, WebError::InvalidThis(BLOB)),
    }
}

fn blob_bytes(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = this_blob(c, this)?;
    let buffer = array_buffer(c, state)?;
    web::upon(c, buffer, Some(Member::BytesView), None, &[])
}

fn blob_stream(c: &mut Context<'_>, this: RootId) -> Outcome {
    let state = this_blob(c, this)?;
    stream(c, state)
}

fn file_member(c: &mut Context<'_>, member: FileMember, this: RootId, args: &[RootId]) -> Outcome {
    match member {
        FileMember::BlobInspect => inspect_blob(c, this, args, false),
        FileMember::FileInspect => inspect_blob(c, this, args, true),
        FileMember::Name | FileMember::LastModified => file_field(c, this, member),
    }
}

/// A File's `name` or `lastModified`.
fn file_field(c: &mut Context<'_>, this: RootId, member: FileMember) -> Outcome {
    let state = file_state(c, this)?;
    get(
        c,
        state,
        if member == FileMember::Name {
            NAME
        } else {
            LAST_MODIFIED
        },
    )
}

fn stream_member(c: &mut Context<'_>, member: StreamMember, args: &[RootId]) -> Outcome {
    match member {
        StreamMember::ReadStep => read_step_member(c),
        StreamMember::TextDecode => text_decode(c, args),
        StreamMember::BytesView => bytes_view(c, args),
        StreamMember::StreamStart => stream_start(c, args),
        StreamMember::StreamPull => stream_pull(c),
        StreamMember::StreamCancel => stream_cancel(c, args),
        StreamMember::StreamStep => stream_step_member(c),
    }
}

/// `ReadStep`: one read of a stream reader's pending part.
fn read_step_member(c: &mut Context<'_>) -> Outcome {
    let [read, promise] = captured(c)?;
    read_step(c, read, promise)?;
    Ok(c.undefined())
}

fn text_decode(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let buffer = arg(c, args, 0);
    let bytes = c
        .with_buffer_bytes_rooted(buffer, <[u8]>::to_vec)
        .unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(c.string_rooted(text))
}

fn bytes_view(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let buffer = arg(c, args, 0);
    let length = web::buffer_length(c, buffer);
    web::uint8_view(c, buffer, 0, length)
}

fn stream_start(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [read] = captured(c)?;
    let controller = arg(c, args, 0);
    put(c, read, CONTROLLER, controller)?;
    Ok(c.undefined())
}

fn stream_pull(c: &mut Context<'_>) -> Outcome {
    let [read] = captured(c)?;
    let promise = deferred(c)?;
    let mut pulls = pending_pulls(c, read)?;
    pulls.push(promise);
    set_pending_pulls(c, read, &pulls)?;
    stream_step(c, read)?;
    Ok(promise)
}

fn stream_cancel(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [read] = captured(c)?;
    let reason = arg(c, args, 0);
    for pending in pending_pulls(c, read)? {
        crate::modules::js::fail(c, pending, reason)?;
    }
    set_pending_pulls(c, read, &[])?;
    Ok(c.undefined())
}

/// `StreamStep`: pull one part for the stream, unless its queue already has room.
fn stream_step_member(c: &mut Context<'_>) -> Outcome {
    let [read] = captured(c)?;
    let controller = get(c, read, CONTROLLER)?;
    let desired = get(c, controller, "desiredSize")?;
    if c.to_number(desired)? < 0.0 {
        settle_first_pull(c, read)?;
        return Ok(c.undefined());
    }
    stream_step(c, read)?;
    Ok(c.undefined())
}

/// A full stream resolves its oldest pending pull with no value.
fn settle_first_pull(c: &mut Context<'_>, read: RootId) -> Result<(), RootedError> {
    let mut pulls = pending_pulls(c, read)?;
    if !pulls.is_empty() {
        let first = pulls.remove(0);
        set_pending_pulls(c, read, &pulls)?;
        crate::modules::js::settle_undefined(c, first)?;
    }
    Ok(())
}

fn object_url_member(c: &mut Context<'_>, member: ObjectUrlMember, args: &[RootId]) -> Outcome {
    match member {
        ObjectUrlMember::CreateObjectUrl => create_object_url(c, args),
        ObjectUrlMember::RevokeObjectUrl => revoke_object_url_member(c, args),
        ObjectUrlMember::ResolveObjectUrl => {
            let url = arg(c, args, 0);
            resolve_object_url(c, url)
        }
    }
}

/// `URL.createObjectURL(blob)`: registers the Blob's handle under a fresh `blob:nodedata:` id.
fn create_object_url(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let object = arg(c, args, 0);
    let Some(state) = slot(c, object)? else {
        return Err(throw(c, WebError::ArgType("obj", BLOB, object)));
    };
    let id = random_uuid();
    let key = c.string_rooted(&id);
    let handle = get(c, state, HANDLE)?;
    let length = get(c, state, LENGTH)?;
    let kind = get(c, state, TYPE)?;
    binding::store(c, key, &[handle, length, kind])?;
    Ok(c.string_rooted(&binding::object_url(&id)))
}

fn revoke_object_url_member(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    if args.is_empty() {
        return missing_arguments(c, "The \"url\" argument must be specified");
    }
    let url = arg(c, args, 0);
    let url = c.to_string(url)?;
    let url = c.string_rooted(&url);
    let undefined = c.undefined();
    binding::revoke_object_url(c, undefined, &[url])
}
