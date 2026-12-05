//! An HTTPS agent's TLS session cache: the sessions it keeps per origin key, evicting the
//! oldest once it holds `maxCachedSessions`.

use super::*;

/// `_cacheSession(key, session)`: stores `session` under `key`, evicting the oldest key
/// when the agent is full; a maximum of zero caches nothing.
pub(super) fn cache_session(
    c: &mut Context<'_>,
    this: RootId,
    key: RootId,
    session: RootId,
) -> Result<(), RootedError> {
    let maximum = get(c, this, "maxCachedSessions")?;
    let maximum = c.to_number(maximum)?;
    if maximum == 0.0 {
        return Ok(());
    }
    let cache = get(c, this, "_sessionCache")?;
    let map = get(c, cache, "map")?;
    let existing = c.get_property_rooted(map, key)?;
    if c.truthy_rooted(existing)? {
        c.set_property_rooted(map, key, session, map)?;
        return Ok(());
    }
    let list = get(c, cache, "list")?;
    let length = get(c, list, "length")?;
    if c.to_number(length)? >= maximum {
        let oldest = call_method(c, list, "shift", &[])?;
        c.delete_property_rooted(map, oldest)?;
    }
    call_method(c, list, "push", &[key])?;
    c.set_property_rooted(map, key, session, map).map(drop)
}

/// `_evictSession(key)`: forgets the session under `key`, if the agent holds one.
pub(super) fn evict_session(
    c: &mut Context<'_>,
    this: RootId,
    key: RootId,
) -> Result<(), RootedError> {
    let cache = get(c, this, "_sessionCache")?;
    let list = get(c, cache, "list")?;
    let index = call_method(c, list, "indexOf", &[key])?;
    let index = c.to_number(index)?;
    if index < 0.0 {
        return Ok(());
    }
    let start = c.number(index);
    let one = c.number(1.0);
    call_method(c, list, "splice", &[start, one])?;
    let map = get(c, cache, "map")?;
    c.delete_property_rooted(map, key).map(drop)
}
