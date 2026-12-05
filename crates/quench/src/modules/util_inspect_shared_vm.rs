//! Node's `util.inspect`, `util.format` and `util.formatWithOptions` (lib/internal/util/inspect.js)
//! in Rust. One formatter serves the `util` module, the console and every coded error that
//! inspects a received value.
mod bases;
mod constructor;
mod entries;
mod errors;
mod formatting;
mod inspector;
mod layout;
mod options;
mod primitives;
mod properties;
mod shape;
mod tables;
mod text;

use crate::modules::js::{Context, get};
use crate::modules::util_shared_vm::type_of_value as type_of;
use inspector::{Extras, Formatter, Inspector};
use quench_runtime::{RootId, RootedError, ValueType};

pub(crate) use crate::modules::keys::INSPECT_CUSTOM;
pub(crate) use errors::is_error;
pub(crate) use formatting::{
    format, format_with_options, format_with_options_operation, inspect, stylize_operation,
};
pub(super) use properties::identifier_key;
pub(crate) use tables::{
    COLOR_ALIASES, COLORS, DEFAULT_OPTIONS, DefaultOption, PRIMORDIALS, STYLES,
};
pub(crate) use text::{js_length, quote_units};

use bases::{function_base, iterator_braces, prefix, typed_array_name};
use entries::array_length;
use primitives::primitive_text;

fn number_of(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

fn is_nullish(c: &Context<'_>, value: RootId) -> bool {
    type_of(c, value).is_nullish()
}

/// The formatter's captured originals and the inspect tables (`UtilIntrinsics::primordials`).
pub(crate) fn primordial(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let primordials = super::util_shared_vm::primordials(c)?;
    get(c, primordials, name)
}

fn call_primordial(
    c: &mut Context<'_>,
    name: &str,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let function = primordial(c, name)?;
    c.call_rooted(function, this, args)
}
