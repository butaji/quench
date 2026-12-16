//! Token collection for `parseArgs`: each option is checked (when strict) and stored, each
//! positional is collected in order.
use super::usage::{check_ambiguous, check_usage, store_option, unexpected_positional};
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// Each token in order: options are checked (when strict) and stored, positionals collected.
pub(super) fn collect_tokens(
    c: &mut Context<'_>,
    op: Operations,
    settings: &Settings,
    tokens: RootId,
    values: RootId,
    positionals: RootId,
) -> Result<(), RootedError> {
    let length = get(c, tokens, "length")?;
    let length = c.to_number(length)? as usize;
    for index in 0..length {
        let key = c.string_rooted(&index.to_string());
        if !c.has_property_rooted(tokens, key)? {
            continue;
        }
        let token = c.get_property_rooted(tokens, key)?;
        let kind = get(c, token, "kind")?;
        if text_is(c, kind, "option")? {
            collect_option(c, op, settings, token, values)?;
        } else if text_is(c, kind, "positional")? {
            collect_positional(c, op, settings.allow_positionals, token, positionals)?;
        }
    }
    Ok(())
}

/// One option token: checked against its usage when strict, then stored into `values`.
fn collect_option(
    c: &mut Context<'_>,
    op: Operations,
    settings: &Settings,
    token: RootId,
    values: RootId,
) -> Result<(), RootedError> {
    if settings.strict {
        check_usage(
            c,
            op,
            settings.options,
            token,
            settings.allow_negative,
            settings.allow_positionals,
        )?;
        check_ambiguous(c, op, token)?;
    }
    store_option(
        c,
        op,
        token,
        settings.options,
        values,
        settings.allow_negative,
    )
}

/// One positional token: rejected unless positionals are allowed, else pushed in order.
fn collect_positional(
    c: &mut Context<'_>,
    op: Operations,
    allow_positionals: bool,
    token: RootId,
    positionals: RootId,
) -> Result<(), RootedError> {
    ensure_built(!allow_positionals, || unexpected_positional(c, token))?;
    let value = get(c, token, "value")?;
    op.push(c, positionals, value)
}
