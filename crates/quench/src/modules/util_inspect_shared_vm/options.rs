//! The inspect options of one call: `ctx` minus its traversal state. `ctx[key] = opts[key]`
//! writes them from an options object, and `getUserOptions` reads them back for a custom
//! inspector.

use super::tables::{
    DEFAULT_BREAK_LENGTH, DEFAULT_COMPACT_LEVELS, DEFAULT_MAX_STRING_LENGTH, DEFAULT_OPTIONS,
};
use super::*;
use crate::modules::console_format_shared_vm::{DEFAULT_DEPTH, DEFAULT_MAX_ARRAY_LENGTH};
use crate::modules::js::number_option;

/// `inspect(value, showHidden, depth, colors)`: the position of the legacy `depth` argument.
const LEGACY_DEPTH_ARGUMENT: usize = 2;
/// `inspect(value, showHidden, depth, colors)`: the position of the legacy `colors` argument.
const LEGACY_COLORS_ARGUMENT: usize = 3;

/// `compact`: `true` writes every container on one line where it fits; a number `n` lets the
/// `n` innermost levels share a line; `false` (`Lines(0)`) never does.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Compact {
    Single,
    Lines(f64),
    Never,
}

/// `sorted`: unsorted, sorted by code units, or sorted by the caller's comparator.
#[derive(Clone, Copy)]
pub(super) enum Sorted {
    No,
    Yes,
    By(RootId),
}

/// `getters`: which accessors run, and whether a `get` or `set` one only.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Getters {
    No,
    All,
    Get,
    Set,
}

/// `stylize`: no colour, SGR colours from `inspect.styles`, or the caller's function.
#[derive(Clone, Copy)]
pub(super) enum Stylize {
    Plain,
    Colors,
    User(RootId),
}

/// The inspect options of one call (`ctx` minus its traversal state).
#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub(super) show_hidden: bool,
    /// `None` for `depth: null`, which never stops.
    pub(super) depth: Option<f64>,
    pub(super) colors: bool,
    pub(super) custom_inspect: bool,
    pub(super) show_proxy: bool,
    pub(super) max_array_length: f64,
    pub(super) max_string_length: f64,
    pub(super) break_length: f64,
    pub(super) compact: Compact,
    pub(super) sorted: Sorted,
    pub(super) getters: Getters,
    pub(super) numeric_separator: bool,
    pub(super) stylize: Stylize,
    /// The caller's options object when it names keys beyond Node's (`ctx.userOptions`).
    pub(super) user_options: Option<RootId>,
}

impl Options {
    /// The options `inspectDefaultOptions` holds now.
    pub(crate) fn defaults(c: &mut Context<'_>) -> Result<Self, RootedError> {
        let mut options = Self {
            show_hidden: false,
            depth: Some(DEFAULT_DEPTH),
            colors: false,
            custom_inspect: true,
            show_proxy: false,
            max_array_length: DEFAULT_MAX_ARRAY_LENGTH as f64,
            max_string_length: DEFAULT_MAX_STRING_LENGTH,
            break_length: DEFAULT_BREAK_LENGTH,
            compact: Compact::Lines(DEFAULT_COMPACT_LEVELS),
            sorted: Sorted::No,
            getters: Getters::No,
            numeric_separator: false,
            stylize: Stylize::Plain,
            user_options: None,
        };
        let defaults = primordial(c, "defaultOptions")?;
        for (name, _) in DEFAULT_OPTIONS {
            let value = get(c, defaults, name)?;
            options.set(c, name, value)?;
        }
        Ok(options)
    }

    /// `ctx[key] = opts[key]`, read as the formatter later reads the key.
    pub(super) fn set(
        &mut self,
        c: &mut Context<'_>,
        name: &str,
        value: RootId,
    ) -> Result<(), RootedError> {
        let number = number_option(c, value);
        let truthy = c.truthy_rooted(value)?;
        match name {
            "depth" | "maxArrayLength" | "maxStringLength" | "breakLength" | "compact" => {
                self.set_measure(c, name, value, number)
            }
            "colors" | "sorted" | "getters" | "stylize" => self.set_mode(c, name, value, truthy)?,
            _ => self.set_flag(name, truthy),
        }
        Ok(())
    }

    /// The measures: `depth`, the length limits, `breakLength` and `compact`.
    fn set_measure(&mut self, c: &mut Context<'_>, name: &str, value: RootId, number: Option<f64>) {
        match name {
            "depth" => self.depth = depth_limit(c, value, number),
            "maxArrayLength" => {
                self.max_array_length = limit(number, type_of(c, value) == ValueType::Null)
            }
            "maxStringLength" => {
                self.max_string_length = limit(number, type_of(c, value) == ValueType::Null)
            }
            "breakLength" => self.break_length = number.unwrap_or(f64::NAN),
            "compact" => self.compact = compact_of(c, value, number),
            _ => {}
        }
    }

    /// The modes: `colors` (which picks the style sheet), `sorted`, `getters` and `stylize`.
    fn set_mode(
        &mut self,
        c: &mut Context<'_>,
        name: &str,
        value: RootId,
        truthy: bool,
    ) -> Result<(), RootedError> {
        match name {
            "colors" => {
                self.colors = truthy;
                if !matches!(self.stylize, Stylize::User(_)) {
                    self.stylize = if truthy {
                        Stylize::Colors
                    } else {
                        Stylize::Plain
                    };
                }
            }
            "sorted" => self.sorted = sorted_of(c, value, truthy)?,
            "getters" => self.getters = getters_of(c, value)?,
            "stylize" if c.is_callable_rooted(value)? => {
                self.stylize = Stylize::User(value);
            }
            _ => {}
        }
        Ok(())
    }

    /// The flags: `showHidden`, `customInspect`, `showProxy` and `numericSeparator`.
    fn set_flag(&mut self, name: &str, truthy: bool) {
        match name {
            "showHidden" => self.show_hidden = truthy,
            "customInspect" => self.custom_inspect = truthy,
            "showProxy" => self.show_proxy = truthy,
            "numericSeparator" => self.numeric_separator = truthy,
            _ => {}
        }
    }

    /// Applies an options object as `inspect(value, opts)` does.
    pub(super) fn apply(
        &mut self,
        c: &mut Context<'_>,
        options: RootId,
    ) -> Result<(), RootedError> {
        if let Some(show_hidden) = c.rooted_value(options).and_then(|value| value.as_bool()) {
            self.show_hidden = show_hidden;
            return Ok(());
        }
        if !c.truthy_rooted(options)? || !c.is_object_rooted(options)? {
            return Ok(());
        }
        for key in c.enumerable_own_keys_rooted(options, false, true)? {
            let Some(name) = c.string_text(key)? else {
                continue;
            };
            if name == "stylize" || DEFAULT_OPTIONS.iter().any(|(default, _)| *default == name) {
                let value = c.get_property_rooted(options, key)?;
                self.set(c, &name, value)?;
            } else if self.user_options.is_none() {
                self.user_options = Some(options);
            }
        }
        Ok(())
    }

    /// The options `inspect(value, opts)` formats with: the defaults, then `opts`.
    pub(crate) fn from_arguments(
        c: &mut Context<'_>,
        args: &[RootId],
    ) -> Result<Self, RootedError> {
        let mut options = Self::defaults(c)?;
        if args.len() > 1 {
            let depth = args
                .get(LEGACY_DEPTH_ARGUMENT)
                .copied()
                .filter(|depth| type_of(c, *depth) != ValueType::Undefined);
            if let Some(depth) = depth {
                options.set(c, "depth", depth)?;
            }
            let colors = args
                .get(LEGACY_COLORS_ARGUMENT)
                .copied()
                .filter(|colors| type_of(c, *colors) != ValueType::Undefined);
            if let Some(colors) = colors {
                options.set(c, "colors", colors)?;
            }
            options.apply(c, args[1])?;
        }
        Ok(options)
    }

    /// `getUserOptions`: what a custom inspector receives as its options.
    pub(super) fn user_object(&self, c: &mut Context<'_>) -> Result<RootId, RootedError> {
        let object = c.object_rooted()?;
        let stylize = self.stylize_value(c)?;
        c.assign_named_property_rooted(object, "stylize", stylize)?;
        for (name, value) in self.option_values(c) {
            c.assign_named_property_rooted(object, name, value)?;
        }
        if let Some(user) = self.user_options {
            copy_user_options(c, object, user)?;
        }
        Ok(object)
    }

    /// The `stylize` function a custom inspector calls: the caller's, or the built-in one.
    fn stylize_value(&self, c: &mut Context<'_>) -> Result<RootId, RootedError> {
        match self.stylize {
            Stylize::User(function) => Ok(function),
            Stylize::Plain | Stylize::Colors => {
                let colors = c.boolean(self.colors);
                c.host_function_named_with_data(
                    crate::host::shared_vm::operation!("utilInspectStylize"),
                    "stylize",
                    colors,
                )
            }
        }
    }

    /// The options a custom inspector receives, under Node's names, in Node's order.
    fn option_values(&self, c: &mut Context<'_>) -> [(&'static str, RootId); 12] {
        [
            ("showHidden", c.boolean(self.show_hidden)),
            ("depth", self.depth_value(c)),
            ("colors", c.boolean(self.colors)),
            ("customInspect", c.boolean(self.custom_inspect)),
            ("showProxy", c.boolean(self.show_proxy)),
            ("maxArrayLength", c.number(self.max_array_length)),
            ("maxStringLength", c.number(self.max_string_length)),
            ("breakLength", c.number(self.break_length)),
            ("compact", self.compact_value(c)),
            ("sorted", self.sorted_value(c)),
            ("getters", self.getters_value(c)),
            ("numericSeparator", c.boolean(self.numeric_separator)),
        ]
    }

    fn depth_value(&self, c: &mut Context<'_>) -> RootId {
        match self.depth {
            Some(depth) => c.number(depth),
            None => c.null(),
        }
    }

    fn compact_value(&self, c: &mut Context<'_>) -> RootId {
        match self.compact {
            Compact::Single => c.boolean(true),
            Compact::Lines(levels) => c.number(levels),
            Compact::Never => c.boolean(false),
        }
    }

    fn sorted_value(&self, c: &mut Context<'_>) -> RootId {
        match self.sorted {
            Sorted::By(function) => function,
            Sorted::Yes => c.boolean(true),
            Sorted::No => c.boolean(false),
        }
    }

    fn getters_value(&self, c: &mut Context<'_>) -> RootId {
        match self.getters {
            Getters::No => c.boolean(false),
            Getters::All => c.boolean(true),
            Getters::Get => c.string_rooted("get"),
            Getters::Set => c.string_rooted("set"),
        }
    }

    pub(super) fn depth_exceeded(&self, recurse_times: usize) -> bool {
        self.depth.is_some_and(|depth| recurse_times as f64 > depth)
    }
}

/// `depth`: `null` never stops, `undefined` is unlimited, anything else is its number.
fn depth_limit(c: &mut Context<'_>, value: RootId, number: Option<f64>) -> Option<f64> {
    match type_of(c, value) {
        ValueType::Null => None,
        ValueType::Undefined => Some(f64::INFINITY),
        _ => Some(number.unwrap_or(f64::NAN)),
    }
}

/// A length limit: `null` is unbounded, anything else is its number.
fn limit(number: Option<f64>, nullish: bool) -> f64 {
    if nullish {
        f64::INFINITY
    } else {
        number.unwrap_or(f64::NAN)
    }
}

/// `compact`: `true` is one line where it fits, a number is that many levels, anything else
/// never shares a line.
fn compact_of(c: &mut Context<'_>, value: RootId, number: Option<f64>) -> Compact {
    match (
        c.rooted_value(value).and_then(|value| value.as_bool()),
        number,
    ) {
        (Some(true), _) => Compact::Single,
        (_, Some(levels)) => Compact::Lines(levels),
        _ => Compact::Never,
    }
}

/// `sorted`: a function sorts with itself as the comparator, a truthy value sorts by code
/// units, anything else leaves the order alone.
fn sorted_of(c: &mut Context<'_>, value: RootId, truthy: bool) -> Result<Sorted, RootedError> {
    Ok(if c.is_callable_rooted(value)? {
        Sorted::By(value)
    } else if truthy {
        Sorted::Yes
    } else {
        Sorted::No
    })
}

/// `getters`: `'get'`, `'set'`, a truthy value for every accessor, or none.
fn getters_of(c: &mut Context<'_>, value: RootId) -> Result<Getters, RootedError> {
    Ok(match c.string_text(value)?.as_deref() {
        Some("get") => Getters::Get,
        Some("set") => Getters::Set,
        _ if c.rooted_value(value).and_then(|value| value.as_bool()) == Some(true) => Getters::All,
        _ => Getters::No,
    })
}

/// `getUserOptions`' copy of the caller's own keys beyond Node's (`ctx.userOptions`).
fn copy_user_options(c: &mut Context<'_>, object: RootId, user: RootId) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(user, true, true)? {
        let value = c.get_property_rooted(user, key)?;
        c.set_property_rooted(object, key, value, object)?;
    }
    Ok(())
}
