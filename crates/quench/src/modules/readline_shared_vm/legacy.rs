//! The legacy `readline.Interface`: `_`-prefixed members and the `question` accessors.

use super::construction::INTERFACE_ARGUMENTS;
use super::install::{LATE_METHODS, METHODS, accessor};
use super::slot::Slot;
use super::{arguments, slot, text};
use crate::modules::js::{Context, Outcome, arg, call_method, get};
use crate::modules::stream_shared_vm::inherit;
use quench_runtime::{RootId, RootedError};

/// The private fields the legacy interface exposes as `_`-prefixed accessors.
const LEGACY_FIELDS: [Slot; 8] = [
    Slot::Decoder,
    Slot::LineBuffer,
    Slot::OldPrompt,
    Slot::PreviousKey,
    Slot::Prompt,
    Slot::QuestionCallback,
    Slot::SawKeyPress,
    Slot::SawReturnAt,
];

/// A legacy alias getter: `this[name]`, the `_`-prefixed member the getter closes over.
pub(crate) fn alias_get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let name = c.host_function_data()?;
    c.get_property_rooted(this, name)
}

/// A private field's legacy accessor pair: the getter and setter close over the symbol.
pub(crate) fn field_get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let key = c.host_function_data()?;
    c.get_property_rooted(this, key)
}

pub(crate) fn field_set(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let key = c.host_function_data()?;
    let value = arg(c, args, 0);
    c.set_property_rooted(this, key, value, this)?;
    Ok(c.undefined())
}

/// `createInterface(input, output, completer, terminal)`, closing over the class.
pub(crate) fn create_interface(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let class = c.host_function_data()?;
    let args: [RootId; INTERFACE_ARGUMENTS] = arguments(c, args);
    c.construct_rooted(class, class, &args)
}

/// The legacy `readline.Interface`: the internal methods also as `_`-prefixed members.
pub(super) fn legacy_interface(c: &mut Context<'_>, base: RootId) -> Outcome {
    let data = c.array_rooted(&[])?;
    let class = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("readlineLegacyConstructor"),
        "Interface",
        data,
    )?;
    let prototype = inherit(c, class, base)?;
    let question = c.host_function_named(
        crate::host::shared_vm::operation!("readlineQuestion"),
        "question",
    )?;
    let key = text(c, "question");
    c.define_data_property_rooted(prototype, key, question, true, true, true)?;
    let custom = promisify_custom(c)?;
    let promised = c.host_function_named(
        crate::host::shared_vm::operation!("readlineQuestionPromise"),
        "question",
    )?;
    c.define_data_property_rooted(question, custom, promised, true, true, true)?;
    let base_prototype = get(c, base, "prototype")?;
    alias_accessors(c, prototype)?;
    field_accessors(c, prototype)?;
    copy_methods(c, prototype, base_prototype)?;
    let index = c.number(0.0);
    c.set_property_rooted(data, index, class, data)?;
    Ok(class)
}

/// The internal methods the legacy interface mirrors: every method but `question`.
fn mirrored_methods() -> impl Iterator<Item = Slot> {
    METHODS
        .iter()
        .chain(LATE_METHODS.iter())
        .map(|(which, _)| *which)
        .filter(|which| !which.is_question())
}

/// Each mirrored method is read through a `_`-prefixed getter that calls the instance method.
fn alias_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for which in mirrored_methods() {
        let name = text(c, which.description());
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("readlineAliasGet"),
            "get",
            name,
        )?;
        let key = slot(c, which)?;
        accessor(c, prototype, key, getter, None)?;
    }
    Ok(())
}

/// Each private field is an accessor pair under its `_`-prefixed name.
fn field_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for which in LEGACY_FIELDS {
        let key = slot(c, which)?;
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("readlineFieldGet"),
            "get",
            key,
        )?;
        let setter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("readlineFieldSet"),
            "set",
            key,
        )?;
        let name = text(c, which.description());
        accessor(c, prototype, name, getter, Some(setter))?;
    }
    Ok(())
}

/// Each mirrored method is copied from the base prototype; `getDisplayPos` also keeps
/// `_getCursorPos`.
fn copy_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    base_prototype: RootId,
) -> Result<(), RootedError> {
    for which in mirrored_methods() {
        let key = slot(c, which)?;
        let original = c.get_property_rooted(base_prototype, key)?;
        let name = text(c, which.description());
        c.define_data_property_rooted(prototype, name, original, true, true, true)?;
        if which == Slot::GetDisplayPos {
            let cursor = get(c, base_prototype, "getCursorPos")?;
            let name = text(c, "_getCursorPos");
            c.define_data_property_rooted(prototype, name, cursor, true, true, true)?;
        }
    }
    Ok(())
}

fn promisify_custom(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let description = text(c, "nodejs.util.promisify.custom");
    call_method(c, symbol, "for", &[description])
}
