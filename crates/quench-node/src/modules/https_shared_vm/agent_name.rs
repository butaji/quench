//! An HTTPS agent's origin name (`Agent.prototype.getName`): the HTTP name extended with the
//! TLS options that tell sockets apart.

use super::*;

/// How a TLS option enters an agent's origin name (`Agent.prototype.getName`).
#[derive(Clone, Copy)]
enum NamePart {
    /// The value when truthy.
    Truthy,
    /// The value when defined.
    Defined,
    /// The value as JSON when truthy.
    Json,
    /// The server name, when it differs from the host.
    Servername,
    /// The PFX when truthy; an array lists each entry's `:buf:passphrase`
    /// (`getPfxAgentKey`).
    Pfx,
}

const NAME_PARTS: [(&str, NamePart); 20] = [
    ("ca", NamePart::Truthy),
    ("cert", NamePart::Truthy),
    ("clientCertEngine", NamePart::Truthy),
    ("ciphers", NamePart::Truthy),
    ("key", NamePart::Truthy),
    ("pfx", NamePart::Pfx),
    ("rejectUnauthorized", NamePart::Defined),
    ("servername", NamePart::Servername),
    ("minVersion", NamePart::Truthy),
    ("maxVersion", NamePart::Truthy),
    ("secureProtocol", NamePart::Truthy),
    ("crl", NamePart::Truthy),
    ("honorCipherOrder", NamePart::Defined),
    ("ecdhCurve", NamePart::Truthy),
    ("dhparam", NamePart::Truthy),
    ("secureOptions", NamePart::Defined),
    ("sessionIdContext", NamePart::Truthy),
    ("sigalgs", NamePart::Json),
    ("privateKeyIdentifier", NamePart::Truthy),
    ("privateKeyEngine", NamePart::Truthy),
];

/// `getName(options)`: the HTTP origin name, then each TLS option's part, then the
/// per-request number of a request that brought its own `checkServerIdentity`.
pub(super) fn name_of(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<String, RootedError> {
    let options = if is_nullish(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    let http = crate::modules::http_shared_vm::module(c)?;
    let http_agent = get(c, http, "Agent")?;
    let prototype = get(c, http_agent, "prototype")?;
    let base = get(c, prototype, "getName")?;
    let name = c.call_rooted(base, this, &[options])?;
    let mut name = c.to_string(name)?;
    for (field, part) in NAME_PARTS {
        name.push(':');
        let value = get(c, options, field)?;
        if matches!(part, NamePart::Pfx) && c.is_array_rooted(value)? {
            push_pfx_entries(c, options, value, &mut name)?;
            continue;
        }
        if part_shown(c, options, part, value)? {
            let value = if matches!(part, NamePart::Json) {
                c.stringify_json_rooted(value)?
            } else {
                value
            };
            name.push_str(&c.to_string(value)?);
        }
    }
    let isolated = per_request_check(c, options)?;
    if c.truthy_rooted(isolated)? {
        name.push_str(&format!(":{}", c.to_string(isolated)?));
    }
    Ok(name)
}

/// Each PFX entry's `:buf:passphrase` (`getPfxAgentKey`): an entry is a `{ buf, passphrase }`
/// object, or a bare buffer that takes the options' passphrase.
fn push_pfx_entries(
    c: &mut Context<'_>,
    options: RootId,
    pfx: RootId,
    name: &mut String,
) -> Result<(), RootedError> {
    let passphrase = get(c, options, "passphrase")?;
    for entry in c.array_like_values_rooted(pfx)? {
        let (mut raw, mut pass) = (entry, passphrase);
        if !is_nullish(c, entry) {
            let buf = get(c, entry, "buf")?;
            raw = if c.truthy_rooted(buf)? { buf } else { entry };
            let own = get(c, entry, "passphrase")?;
            pass = if c.truthy_rooted(own)? {
                own
            } else {
                passphrase
            };
        }
        name.push_str(&format!(":{}:{}", c.to_string(raw)?, c.to_string(pass)?));
    }
    Ok(())
}

/// Whether a TLS option's value enters the origin name, by the option's part.
fn part_shown(
    c: &mut Context<'_>,
    options: RootId,
    part: NamePart,
    value: RootId,
) -> Result<bool, RootedError> {
    Ok(match part {
        NamePart::Truthy | NamePart::Pfx | NamePart::Json => c.truthy_rooted(value)?,
        NamePart::Defined => !is_undefined(c, value),
        NamePart::Servername => {
            let host = get(c, options, "host")?;
            c.truthy_rooted(value)? && !c.strict_equal_rooted(value, host)?
        }
    })
}
