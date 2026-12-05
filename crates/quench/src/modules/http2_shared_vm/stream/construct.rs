//! Stream construction: the `Http2Stream` constructor's state, and the server and client
//! constructors that add their protocol state to it.

use super::state::init;
use super::*;

/// `new Http2Stream(session, options)`.
pub(super) fn initialize(
    c: &mut Context<'_>,
    this: RootId,
    session: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let options = if c.is_object_rooted(options)? {
        options
    } else {
        c.object_rooted()?
    };
    put_bool(c, options, "allowHalfOpen", true)?;
    put_bool(c, options, "decodeStrings", false)?;
    put_bool(c, options, "autoDestroy", false)?;
    let duplex = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Duplex)
    })?;
    c.call_rooted(duplex, this, &[options])?;
    call_method(c, this, "cork", &[])?;
    put_slot(c, this, Slot::Session, session)?;
    if let Some(session_key) = handle_of(c, session)? {
        register_handle(c, this, session_key)?;
    }
    let readable_state = get(c, this, "_readableState")?;
    put_bool(c, readable_state, "readingMore", true)?;
    reset_slots(c, this)
}

/// Record the stream's host handle under its session, pending until the stream has an id.
fn register_handle(c: &mut Context<'_>, this: RootId, session_key: u64) -> Result<(), RootedError> {
    let object = c.retain(this)?;
    let key = with_state(c, |state| {
        let key = state.allocate();
        state.streams.insert(
            key,
            StreamHandle {
                object,
                session: session_key,
                id: None,
                writes: Default::default(),
                request: None,
            },
        );
        if let Some(handle) = state.sessions.get_mut(&session_key) {
            handle.pending.push(key);
        }
        key
    });
    put_slot_number(c, this, Slot::Handle, key as f64)?;
    Ok(())
}

/// The slots a new stream starts with: no timeout, no flags, no reset code, nothing read.
fn reset_slots(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let null = c.null();
    put_slot(c, this, Slot::Timeout, null)?;
    put_slot_number(c, this, Slot::Flags, 0.0)?;
    put_slot_number(c, this, Slot::RstCode, f64::from(ErrorCode::NoError as u32))?;
    put_slot_bool(c, this, Slot::DidRead, false)?;
    put_slot_bool(c, this, Slot::TrailersReady, false)?;
    put_slot_bool(c, this, Slot::EndAfterHeaders, false)?;
    put_slot_bool(c, this, Slot::ShutdownWritableCalled, false)?;
    put_slot(c, this, Slot::Request, null)?;
    Ok(())
}

/// `ServerHttp2Stream`'s constructor: the stream of a received request.
pub(super) fn server_construct(c: &mut Context<'_>, this: RootId, at: Args<'_>) -> Outcome {
    let [session, _, id, options, headers] = at.take();
    initialize(c, this, session, options)?;
    let id = c.to_number(id)? as u32;
    init(c, this, id)?;
    let scheme = get(c, headers, headers::SCHEME)?;
    put_slot(c, this, Slot::Protocol, scheme)?;
    let authority = headers::authority(c, headers)?;
    put_slot(c, this, Slot::Authority, authority)?;
    Ok(at.undefined)
}

/// `ClientHttp2Stream`'s constructor: the stream of an outgoing request.
pub(super) fn client_construct(c: &mut Context<'_>, this: RootId, at: Args<'_>) -> Outcome {
    let [session, _, id, options] = at.take();
    initialize(c, this, session, options)?;
    set_flag(c, this, stream_flags::HEADERS_SENT, true)?;
    if !is_undefined(c, id) {
        let id = c.to_number(id)? as u32;
        init(c, this, id)?;
    }
    let listener = closure(c, Member::HeadersContinue, &[])?;
    on(c, this, "headers", listener)?;
    Ok(at.undefined)
}
