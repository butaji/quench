//! Node argument parsing over the shared VM's original ECMAScript operations.
use crate::modules::js::{Context, define, get, is_nullish, node_host, node_state};
use quench_runtime::{RootId, RootedError};

#[path = "util_parse_args_shared_vm/tokens.rs"]
mod tokens;
#[path = "util_parse_args_shared_vm/usage.rs"]
mod usage;
#[path = "util_parse_args_shared_vm/validation.rs"]
mod validation;

use tokens::tokenize;
use usage::{check_ambiguous, check_usage, store_option, unexpected_positional};
use validation::{validate_array, validate_boolean, validate_object, validate_options};

/// The characters of `--`, the prefix of a long option.
const LONG_PREFIX_LENGTH: usize = 2;
/// The characters of `-x`, a short option.
const SHORT_OPTION_LENGTH: usize = 2;
/// The characters of `no-`, the negation prefix of a boolean option.
const NEGATION_PREFIX_LENGTH: usize = 3;
/// The `process.argv` index of the first user argument of a script: after the executable and
/// the script.
const SCRIPT_ARGV_START: f64 = 2.0;

fn undefined(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value).is_some_and(|v| v.is_undefined())
}

/// Private captured primordials are VM values, so the ordinary GC owns their
/// lifetime and native calls retain the shared coercion/proxy/species semantics.
#[derive(Clone, Copy)]
struct Operations(RootId);
impl Operations {
    fn call(
        self,
        c: &mut Context<'_>,
        name: &str,
        receiver: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let function = get(c, self.0, name)?;
        c.call_rooted(function, receiver, args)
    }
    fn own(self, c: &mut Context<'_>, object: RootId, key: RootId) -> Result<bool, RootedError> {
        let receiver = c.undefined();
        let value = self.call(c, "objectHasOwn", receiver, &[object, key])?;
        c.truthy_rooted(value)
    }
    fn own_value(
        self,
        c: &mut Context<'_>,
        object: RootId,
        key: RootId,
    ) -> Result<RootId, RootedError> {
        if self.own(c, object, key)? {
            c.get_property_rooted(object, key)
        } else {
            Ok(c.undefined())
        }
    }
    fn named(self, c: &mut Context<'_>, object: RootId, name: &str) -> Result<RootId, RootedError> {
        let key = c.string_rooted(name);
        self.own_value(c, object, key)
    }
    fn option(
        self,
        c: &mut Context<'_>,
        options: RootId,
        name: RootId,
        property: &str,
    ) -> Result<RootId, RootedError> {
        if self.own(c, options, name)? {
            let config = c.get_property_rooted(options, name)?;
            self.named(c, config, property)
        } else {
            Ok(c.undefined())
        }
    }
    fn entries(self, c: &mut Context<'_>, object: RootId) -> Result<RootId, RootedError> {
        let receiver = c.undefined();
        self.call(c, "objectEntries", receiver, &[object])
    }
    fn push(self, c: &mut Context<'_>, array: RootId, value: RootId) -> Result<(), RootedError> {
        self.call(c, "arrayPush", array, &[value])?;
        Ok(())
    }
    fn char_at(
        self,
        c: &mut Context<'_>,
        value: RootId,
        index: usize,
    ) -> Result<RootId, RootedError> {
        let index = c.number(index as f64);
        self.call(c, "stringCharAt", value, &[index])
    }
    fn slice(
        self,
        c: &mut Context<'_>,
        value: RootId,
        start: usize,
        end: Option<RootId>,
    ) -> Result<RootId, RootedError> {
        let start = c.number(start as f64);
        let end = end.unwrap_or_else(|| c.undefined());
        self.call(c, "stringSlice", value, &[start, end])
    }
    fn starts(self, c: &mut Context<'_>, value: RootId, prefix: &str) -> Result<bool, RootedError> {
        let prefix = c.string_rooted(prefix);
        let answer = self.call(c, "stringStartsWith", value, &[prefix])?;
        c.truthy_rooted(answer)
    }
    fn string_type(
        self,
        c: &mut Context<'_>,
        options: RootId,
        name: RootId,
    ) -> Result<bool, RootedError> {
        let value = self.option(c, options, name, "type")?;
        let string = c.string_rooted("string");
        c.strict_equal_rooted(value, string)
    }
    fn find_long(
        self,
        c: &mut Context<'_>,
        options: RootId,
        short: RootId,
    ) -> Result<RootId, RootedError> {
        validate_object(c, options, &"options".encode_utf16().collect::<Vec<_>>())?;
        let entries = self.entries(c, options)?;
        let length = get(c, entries, "length")?;
        let length = c.to_number(length)? as usize;
        for index in 0..length {
            let entry = get(c, entries, &index.to_string())?;
            let config = get(c, entry, "1")?;
            let value = self.named(c, config, "short")?;
            if c.strict_equal_rooted(value, short)? {
                return get(c, entry, "0");
            }
        }
        Ok(short)
    }
}
fn original(c: &mut Context<'_>, holder: RootId, name: &str) -> Result<RootId, RootedError> {
    c.materialized_startup_data_property_rooted(holder, name)?
        .ok_or_else(|| RootedError::host(format!("missing startup intrinsic {name}")))
}

/// The original methods the parser reads, by constructor: whether they sit on its prototype,
/// and each method's name and operation key.
const ORIGINALS: &[(&str, bool, &[(&str, &str)])] = &[
    (
        "Array",
        true,
        &[
            ("slice", "arraySlice"),
            ("shift", "arrayShift"),
            ("unshift", "arrayUnshift"),
            ("push", "arrayPush"),
            ("map", "arrayMap"),
        ],
    ),
    (
        "Object",
        false,
        &[("hasOwn", "objectHasOwn"), ("entries", "objectEntries")],
    ),
    ("Reflect", false, &[("apply", "reflectApply")]),
    (
        "String",
        true,
        &[
            ("charAt", "stringCharAt"),
            ("startsWith", "stringStartsWith"),
            ("includes", "stringIncludes"),
            ("indexOf", "stringIndexOf"),
            ("slice", "stringSlice"),
        ],
    ),
];

pub(crate) fn function(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let api = c.null_object_rooted()?;
    let global = c.global_root()?;
    for &(constructor, prototype, methods) in ORIGINALS {
        let constructor = original(c, global, constructor)?;
        let owner = if prototype {
            original(c, constructor, "prototype")?
        } else {
            constructor
        };
        for &(method, key) in methods {
            let function = original(c, owner, method)?;
            define(c, api, key, function)?;
        }
    }
    c.host_function_with_data(crate::host::shared_vm::operation!("parseArgs"), api)
}

fn positional(c: &mut Context<'_>, index: RootId, value: RootId) -> Result<RootId, RootedError> {
    let token = c.object_rooted()?;
    let kind = c.string_rooted("positional");
    define(c, token, "kind", kind)?;
    define(c, token, "index", index)?;
    define(c, token, "value", value)?;
    Ok(token)
}
fn option_token(
    c: &mut Context<'_>,
    name: RootId,
    raw: RootId,
    index: RootId,
    value: RootId,
    inline: Option<bool>,
) -> Result<RootId, RootedError> {
    let token = c.object_rooted()?;
    let kind = c.string_rooted("option");
    define(c, token, "kind", kind)?;
    define(c, token, "name", name)?;
    define(c, token, "rawName", raw)?;
    define(c, token, "index", index)?;
    define(c, token, "value", value)?;
    let inline = match inline {
        Some(value) => c.boolean(value),
        None => c.undefined(),
    };
    define(c, token, "inlineValue", inline)?;
    Ok(token)
}

fn text_is(c: &mut Context<'_>, value: RootId, text: &str) -> Result<bool, RootedError> {
    let expected = c.string_rooted(text);
    c.strict_equal_rooted(value, expected)
}
fn affix(
    c: &mut Context<'_>,
    prefix: &str,
    value: RootId,
    suffix: &str,
) -> Result<RootId, RootedError> {
    let mut units = prefix.encode_utf16().collect::<Vec<_>>();
    units.extend(c.to_string_code_units(value)?);
    units.extend(suffix.encode_utf16());
    Ok(c.string_units_rooted(&units))
}
fn length_above(c: &mut Context<'_>, value: RootId, minimum: f64) -> Result<bool, RootedError> {
    let length = get(c, value, "length")?;
    let minimum = c.number(minimum);
    c.greater_than_rooted(length, minimum)
}
fn length_at_most(c: &mut Context<'_>, value: RootId, maximum: f64) -> Result<bool, RootedError> {
    let length = get(c, value, "length")?;
    let maximum = c.number(maximum);
    // The constant cannot run guest conversion hooks; reversing the operands
    // preserves both numeric comparison and the observable conversion order.
    c.greater_equal_rooted(maximum, length)
}

/// Called only by the captured Array.prototype.map after the option terminator.
/// Its counter is private VM data, retaining normal species/definition effects.
pub(crate) fn positional_map(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let index = get(c, state, "index")?;
    let index = c.to_number(index)? + 1.0;
    let index = c.number(index);
    define(c, state, "index", index)?;
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    positional(c, index, value)
}

fn config_value(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
    name: &str,
    fallback: RootId,
) -> Result<RootId, RootedError> {
    let value = op.named(c, config, name)?;
    Ok(if is_nullish(c, value) {
        fallback
    } else {
        value
    })
}

fn main_args(c: &mut Context<'_>, op: Operations) -> Result<RootId, RootedError> {
    let process = node_state(c)
        .borrow()
        .process_module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let argv = get(c, process, "argv")?;
    // Read the normalized startup fact, independent of public argv metadata.
    let eval = node_host(c).eval_source_nonempty;
    let start = c.number(if eval { 1.0 } else { SCRIPT_ARGV_START });
    op.call(c, "arraySlice", argv, &[start])
}

/// The validated settings of one `parseArgs` call.
struct Settings {
    args: RootId,
    options: RootId,
    strict: bool,
    allow_positionals: bool,
    allow_negative: bool,
    tokens_requested: bool,
}

/// Reads and validates the config: `args`, the flags and `options`.
fn read_settings(
    c: &mut Context<'_>,
    op: Operations,
    config: RootId,
) -> Result<Settings, RootedError> {
    let args = op.named(c, config, "args")?;
    let args = if is_nullish(c, args) {
        main_args(c, op)?
    } else {
        args
    };
    let yes = c.boolean(true);
    let strict = config_value(c, op, config, "strict", yes)?;
    let strict_truthy = c.truthy_rooted(strict)?;
    let default_positionals = c.boolean(!strict_truthy);
    let allow_positionals = config_value(c, op, config, "allowPositionals", default_positionals)?;
    let no = c.boolean(false);
    let tokens_requested = config_value(c, op, config, "tokens", no)?;
    let allow_negative = config_value(c, op, config, "allowNegative", no)?;
    let options = op.named(c, config, "options")?;
    let options = if is_nullish(c, options) {
        c.null_object_rooted()?
    } else {
        options
    };
    validate_array(c, args, &"args".encode_utf16().collect::<Vec<_>>())?;
    Ok(Settings {
        args,
        options,
        strict: validate_boolean(c, strict, &"strict".encode_utf16().collect::<Vec<_>>())?,
        allow_positionals: validate_boolean(
            c,
            allow_positionals,
            &"allowPositionals".encode_utf16().collect::<Vec<_>>(),
        )?,
        tokens_requested: validate_boolean(
            c,
            tokens_requested,
            &"tokens".encode_utf16().collect::<Vec<_>>(),
        )?,
        allow_negative: validate_boolean(
            c,
            allow_negative,
            &"allowNegative".encode_utf16().collect::<Vec<_>>(),
        )?,
    })
}

pub(crate) fn parse(
    c: &mut Context<'_>,
    _: RootId,
    arguments: &[RootId],
) -> Result<RootId, RootedError> {
    let op = Operations(c.host_function_data()?);
    let mut config = arguments.first().copied().unwrap_or_else(|| c.undefined());
    if undefined(c, config) {
        config = c.null_object_rooted()?;
    }
    let settings = read_settings(c, op, config)?;
    validate_options(c, op, settings.options)?;

    let tokens = tokenize(c, op, settings.args, settings.options)?;
    let values = c.null_object_rooted()?;
    let positionals = c.array_rooted(&[])?;
    let result = c.object_rooted()?;
    define(c, result, "values", values)?;
    define(c, result, "positionals", positionals)?;
    if settings.tokens_requested {
        define(c, result, "tokens", tokens)?;
    }
    collect_tokens(c, op, &settings, tokens, values, positionals)?;
    apply_defaults(c, op, settings.options, values)?;
    Ok(result)
}

/// Each token in order: options are checked (when strict) and stored, positionals collected.
fn collect_tokens(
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
            )?;
        } else if text_is(c, kind, "positional")? {
            if !settings.allow_positionals {
                return Err(unexpected_positional(c, token)?);
            }
            let value = get(c, token, "value")?;
            op.push(c, positionals, value)?;
        }
    }
    Ok(())
}

/// Each option's `default` for a name no argument gave a value (`__proto__` excepted).
fn apply_defaults(
    c: &mut Context<'_>,
    op: Operations,
    options: RootId,
    values: RootId,
) -> Result<(), RootedError> {
    let entries = op.entries(c, options)?;
    let length = get(c, entries, "length")?;
    let length = c.to_number(length)? as usize;
    for index in 0..length {
        let entry = get(c, entries, &index.to_string())?;
        let name = get(c, entry, "0")?;
        let config = get(c, entry, "1")?;
        let default = op.named(c, config, "default")?;
        if !undefined(c, default) {
            let current = c.get_property_rooted(values, name)?;
            if undefined(c, current) {
                let default = op.named(c, config, "default")?;
                if !text_is(c, name, "__proto__")? {
                    c.set_property_rooted(values, name, default, values)?;
                }
            }
        }
    }
    Ok(())
}
