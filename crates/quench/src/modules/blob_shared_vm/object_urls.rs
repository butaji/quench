//! Object URLs: `URL.createObjectURL` registration, its revocation and resolution.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member as TableMember, install_members};
use super::*;

/// Fills `bytes` from the system's random source, or the hasher's random keys without one.
pub(crate) fn fill_random(bytes: &mut [u8]) {
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut source| std::io::Read::read_exact(&mut source, bytes));
    if filled.is_err() {
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(std::mem::size_of::<u64>()) {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_usize(chunk.as_ptr() as usize);
            chunk.copy_from_slice(&hasher.finish().to_le_bytes()[..chunk.len()]);
        }
    }
}

/// `buffer.resolveObjectURL(url)`.
pub(crate) fn resolve_object_url(c: &mut Context<'_>, url: RootId) -> Outcome {
    let url = c.to_string(url)?;
    let Some(id) = binding::object_url_id(&url) else {
        return Ok(c.undefined());
    };
    let id = c.string_rooted(&id);
    let entry = binding::lookup(c, id)?;
    if is_undefined(c, entry) {
        return Ok(entry);
    }
    let handle = get(c, entry, "0")?;
    let length = get(c, entry, "1")?;
    let length = c.to_number(length)?;
    let kind = get(c, entry, "2")?;
    from_handle(c, handle, length, kind)
}

/// Defines `URL.createObjectURL` and `URL.revokeObjectURL` on the URL class.
pub(crate) fn install_url_statics(c: &mut Context<'_>, url: RootId) -> Result<(), RootedError> {
    for (name, member) in [
        ("createObjectURL", Member::CreateObjectUrl),
        ("revokeObjectURL", Member::RevokeObjectUrl),
    ] {
        let method = web::method_function(c, member, name, 1)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            url,
            &[
                TableMember::Data(Key::Rooted(key), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[method],
        )?;
    }
    Ok(())
}

/// `buffer.resolveObjectURL`.
pub(crate) fn resolve_object_url_function(c: &mut Context<'_>) -> Outcome {
    web::method_function(c, Member::ResolveObjectUrl, "resolveObjectURL", 1)
}
