//! The legacy `readline.Interface`: `_`-prefixed members and the `question` accessors.

use super::construction::INTERFACE_ARGUMENTS;
use super::install::{LATE_METHODS, METHODS};
use super::slot::Slot;
use super::{slot, text};
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, DataValue, FunctionName, Key, Member, Method, MethodData,
    install_members,
};
use crate::modules::js::{Context, Outcome, arg, call_method, first_args, get};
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
    let args: [RootId; INTERFACE_ARGUMENTS] = first_args(c, args);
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
    let question_method = [Member::method(
        "question",
        crate::host::shared_vm::marked_operation!("readlineQuestion"),
        MethodData::Plain,
    )];
    install_members(c, prototype, &question_method, Attrs::ENUMERABLE, &[])?;
    let question = get(c, prototype, "question")?;
    let custom = promisify_custom(c)?;
    let promised = [Member::Method(
        Method::keyed(
            Key::Rooted(custom),
            crate::host::shared_vm::marked_operation!("readlineQuestionPromise"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("question")),
    )];
    install_members(c, question, &promised, Attrs::ENUMERABLE, &[])?;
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
/// The getter's data is the method's description.
fn alias_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let mut members = Vec::new();
    for which in mirrored_methods() {
        members.push(Member::Accessor(Accessor {
            key: Key::Rooted(slot(c, which)?),
            getter: crate::host::shared_vm::marked_operation!("readlineAliasGet"),
            setter: None,
            getter_data: MethodData::Text(which.description()),
            setter_data: MethodData::Text(which.description()),
            naming: AccessorName::Bare,
        }));
    }
    install_members(c, prototype, &members, Attrs::HIDDEN, &[])
}

/// Each private field is an accessor pair under its `_`-prefixed name. Its getter and setter
/// close over the field's symbol, which is the accessor's capture.
fn field_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let mut keys = Vec::with_capacity(LEGACY_FIELDS.len());
    for which in LEGACY_FIELDS {
        keys.push(slot(c, which)?);
    }
    let members = LEGACY_FIELDS
        .iter()
        .enumerate()
        .map(|(index, which)| {
            Member::Accessor(Accessor {
                key: Key::Name(which.description()),
                getter: crate::host::shared_vm::marked_operation!("readlineFieldGet"),
                setter: Some(crate::host::shared_vm::marked_operation!("readlineFieldSet")),
                getter_data: MethodData::Capture(index),
                setter_data: MethodData::Capture(index),
                naming: AccessorName::Bare,
            })
        })
        .collect::<Vec<_>>();
    install_members(c, prototype, &members, Attrs::HIDDEN, &keys)
}

/// Each mirrored method is copied from the base prototype; `getDisplayPos` also keeps
/// `_getCursorPos`.
fn copy_methods(
    c: &mut Context<'_>,
    prototype: RootId,
    base_prototype: RootId,
) -> Result<(), RootedError> {
    let mut members = Vec::new();
    let mut values = Vec::new();
    for which in mirrored_methods() {
        let key = slot(c, which)?;
        let original = c.get_property_rooted(base_prototype, key)?;
        members.push(Member::Data(
            Key::Name(which.description()),
            DataValue::Capture(values.len()),
        ));
        values.push(original);
        if which == Slot::GetDisplayPos {
            let cursor = get(c, base_prototype, "getCursorPos")?;
            members.push(Member::Data(
                Key::Name("_getCursorPos"),
                DataValue::Capture(values.len()),
            ));
            values.push(cursor);
        }
    }
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &values)
}

fn promisify_custom(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let description = text(c, "nodejs.util.promisify.custom");
    call_method(c, symbol, "for", &[description])
}
