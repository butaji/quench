//! WebIDL conversions of SubtleCrypto arguments: each argument's value, or the TypeError
//! or DOMException its conversion raises, with the method name in the message.

use super::*;

/// The suffixes of the first three ordinals; the rest are `th`.
const ORDINAL_SUFFIXES: [&str; 3] = ["st", "nd", "rd"];

/// A SubtleCrypto argument's position in the call, in WebIDL order.
#[derive(Clone, Copy)]
pub(super) enum Arg {
    First,
    Second,
    Third,
    Fourth,
    Fifth,
    Sixth,
    Seventh,
}

impl Arg {
    fn index(self) -> usize {
        self as usize
    }
}

/// The argument at `position`, or `undefined` when the call passed fewer.
pub(super) fn argument(c: &mut Context<'_>, args: &[RootId], position: Arg) -> RootId {
    arg(c, args, position.index())
}

/// The English ordinal of an argument position (`1st`, `2nd`, ... `7th`).
fn ordinal(position: Arg) -> String {
    let index = position.index();
    let suffix = ORDINAL_SUFFIXES.get(index).copied().unwrap_or("th");
    format!("{}{suffix}", index + 1)
}

/// One SubtleCrypto call's context: the method name, for error prefixes.
#[derive(Clone, Copy)]
pub(super) struct Call {
    pub(super) method: &'static str,
}

impl Call {
    pub(super) fn prefix(self) -> String {
        format!("Failed to execute '{}' on 'SubtleCrypto'", self.method)
    }

    /// A `BufferSource` argument's bytes; shared memory is no BufferSource.
    pub(super) fn buffer_source(
        self,
        c: &mut Context<'_>,
        args: &[RootId],
        slot: Arg,
    ) -> Result<Vec<u8>, RootedError> {
        const NOT_INSTANCE: &str =
            "is not instance of ArrayBuffer, Buffer, TypedArray, or DataView.";
        let value = argument(c, args, slot);
        let shared = |c: &mut Context<'_>, value: RootId| {
            c.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::SharedArrayBuffer)
        };
        let problem = if shared(c, value)? {
            NOT_INSTANCE
        } else if c
            .has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::ArrayBufferView)?
            && {
                let buffer = c.get_named_property_rooted(value, quench_runtime::static_name!("buffer"))?;
                shared(c, buffer)?
            }
        {
            "is a view on a SharedArrayBuffer, which is not allowed."
        } else {
            match buffer_bytes(c, value) {
                Some(bytes) => return Ok(bytes),
                None => NOT_INSTANCE,
            }
        };
        let message = format!("{}: {} argument {problem}", self.prefix(), ordinal(slot));
        Err(errors::throw(
            c,
            CryptoError::InvalidArgTypeMessage(message),
        ))
    }

    pub(super) fn crypto_key(
        self,
        c: &mut Context<'_>,
        args: &[RootId],
        slot: Arg,
    ) -> Result<(RootId, Arc<Key>, KeyAlgorithm, bool, Vec<Usage>), RootedError> {
        let value = argument(c, args, slot);
        match crypto_key_state(c, value)? {
            Some((key, algorithm, extractable, usages)) => {
                Ok((value, key, algorithm, extractable, usages))
            }
            None => {
                let message = format!(
                    "{}: {} argument is not of type CryptoKey.",
                    self.prefix(),
                    ordinal(slot)
                );
                Err(errors::throw(
                    c,
                    CryptoError::InvalidArgTypeMessage(message),
                ))
            }
        }
    }

    pub(super) fn boolean(
        self,
        c: &mut Context<'_>,
        args: &[RootId],
        slot: Arg,
    ) -> Result<bool, RootedError> {
        let value = argument(c, args, slot);
        c.truthy_rooted(value)
    }

    pub(super) fn format(
        self,
        c: &mut Context<'_>,
        args: &[RootId],
        slot: Arg,
    ) -> Result<KeyFormat, RootedError> {
        let value = argument(c, args, slot);
        let text = c.to_string(value)?;
        match text.as_str() {
            "raw" => Ok(KeyFormat::Raw),
            "pkcs8" => Ok(KeyFormat::Pkcs8),
            "spki" => Ok(KeyFormat::Spki),
            "jwk" => Ok(KeyFormat::Jwk),
            _ => {
                let message = format!(
                    "{}: {} argument value '{text}' is not a valid enum value of type KeyFormat.",
                    self.prefix(),
                    ordinal(slot)
                );
                Err(errors::throw(
                    c,
                    CryptoError::InvalidArgValueMessage(message),
                ))
            }
        }
    }

    pub(super) fn usages(
        self,
        c: &mut Context<'_>,
        args: &[RootId],
        slot: Arg,
    ) -> Result<Vec<Usage>, RootedError> {
        let value = argument(c, args, slot);
        if !c.is_object_rooted(value)? {
            let message = format!(
                "{}: {} argument can not be converted to sequence.",
                self.prefix(),
                ordinal(slot)
            );
            return Err(errors::throw(
                c,
                CryptoError::InvalidArgTypeMessage(message),
            ));
        }
        let mut usages = Vec::new();
        for (position, item) in c.array_like_values_rooted(value)?.into_iter().enumerate() {
            let text = c.to_string(item)?;
            let Some(&(usage, _)) = USAGES.iter().find(|(_, name)| *name == text) else {
                let message = format!(
                    "{}: {} argument, index {position} value '{text}' is not a valid enum value of type KeyUsage.",
                    self.prefix(),
                    ordinal(slot)
                );
                return Err(errors::throw(
                    c,
                    CryptoError::InvalidArgValueMessage(message),
                ));
            };
            if !usages.contains(&usage) {
                usages.push(usage);
            }
        }
        Ok(usages)
    }
}

/// The `KeyFormat` enum's values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyFormat {
    Raw,
    Pkcs8,
    Spki,
    Jwk,
}

pub(super) fn format_name(format: KeyFormat) -> &'static str {
    match format {
        KeyFormat::Raw => "raw",
        KeyFormat::Pkcs8 => "pkcs8",
        KeyFormat::Spki => "spki",
        KeyFormat::Jwk => "jwk",
    }
}
