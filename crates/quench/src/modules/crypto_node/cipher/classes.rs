//! The `Cipheriv` and `Decipheriv` classes: their constructors and the methods they share.
use super::super::{Class, Members, define_methods, subclass};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, get};
use quench_runtime::{RootId, RootedError};

/// The methods both classes share, and each one's own.
const SHARED_METHODS: [(&str, MarkedOperation); 5] = [
    ("_transform", marked_operation!("cryptoCipherTransform")),
    ("_flush", marked_operation!("cryptoCipherFlush")),
    ("update", marked_operation!("cryptoCipherUpdate")),
    ("final", marked_operation!("cryptoCipherFinal")),
    (
        "setAutoPadding",
        marked_operation!("cryptoCipherSetAutoPadding"),
    ),
];

/// Each class: its class tag, constructor operation, JS name and the one method it alone has.
const CLASS_SPECS: [(Class, MarkedOperation, &str, (&str, MarkedOperation)); 2] = [
    (
        Class::Cipheriv,
        marked_operation!("cryptoCipheriv"),
        "Cipheriv",
        ("getAuthTag", marked_operation!("cryptoCipherGetAuthTag")),
    ),
    (
        Class::Decipheriv,
        marked_operation!("cryptoDecipheriv"),
        "Decipheriv",
        ("setAuthTag", marked_operation!("cryptoCipherSetAuthTag")),
    ),
];

pub(crate) fn build(
    c: &mut Context<'_>,
    lazy: RootId,
) -> Result<Vec<(Class, RootId)>, RootedError> {
    let mut classes = Vec::new();
    for (class, operation, name, own) in CLASS_SPECS {
        let constructor = subclass(c, operation, name, lazy)?;
        let prototype = get(c, constructor, "prototype")?;
        define_methods(c, prototype, &SHARED_METHODS, Members::Assigned)?;
        define_methods(
            c,
            prototype,
            &[own, ("setAAD", marked_operation!("cryptoCipherSetAad"))],
            Members::Assigned,
        )?;
        classes.push((class, constructor));
    }
    Ok(classes)
}
