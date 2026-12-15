//! `node:vm` (lib/vm.js): `Script` over the binding's `ContextifyScript`, contexts made by
//! `createContext`, the `run*` conveniences, `compileFunction` and `measureMemory`.
//!
//! The binding (`contextify_shared_vm`) owns compiled code and contexts; this layer validates
//! Node's options and maps them onto the binding's positional arguments.
#[path = "vm_shared_vm/args.rs"]
mod args;
#[path = "vm_shared_vm/compile.rs"]
mod compile;
#[path = "vm_shared_vm/context.rs"]
mod context;
#[path = "vm_shared_vm/memory.rs"]
mod memory;
#[path = "vm_shared_vm/run.rs"]
mod run;
#[path = "vm_shared_vm/script.rs"]
mod script;

pub(crate) use compile::compile_function;
pub(crate) use context::{create_context, is_context};
pub(crate) use memory::measure_memory;
pub(crate) use run::{create_script, run_in_context, run_in_new_context, run_in_this_context};
pub(crate) use script::{
    script, script_run_in_context, script_run_in_new_context, script_run_in_this_context,
};

use crate::modules::event_target_shared_vm::{Attrs, Attr, DataValue, Key, Member, install_members};
use crate::host::shared_vm::operation;
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};
use script::script_class;

/// `vm.constants`: each symbol's description, in Node's order.
mod constant {
    pub(super) const USE_MAIN_CONTEXT_DEFAULT_LOADER: (&str, &str) = (
        "USE_MAIN_CONTEXT_DEFAULT_LOADER",
        "vm_dynamic_import_main_context_default",
    );
    pub(super) const DONT_CONTEXTIFY: (&str, &str) =
        ("DONT_CONTEXTIFY", "vm_context_no_contextify");
}

fn constants(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0builtin:vm-constants", |c| {
        let constants = c.null_object_rooted()?;
        for (name, description) in [
            constant::USE_MAIN_CONTEXT_DEFAULT_LOADER,
            constant::DONT_CONTEXTIFY,
        ] {
            let symbol = c.symbol_rooted(Some(description));
            let key = c.string_rooted(name);
            install_members(
                c,
                constants,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::of(&[Attr::Enumerable]),
                &[symbol],
            )?;
        }
        c.prevent_extensions_rooted(constants)?;
        Ok(constants)
    })
}

fn constant_symbol(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let constants = constants(c)?;
    crate::modules::js::get(c, constants, name)
}

/// The `vm` module's exports, in Node's order.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = c.object_rooted()?;
    let script = script_class(c)?;
    c.assign_named_property_rooted(module, "Script", script)?;
    for (name, function) in [
        ("createContext", operation!("vmCreateContext")),
        ("createScript", operation!("vmCreateScript")),
        ("runInContext", operation!("vmRunInContext")),
        ("runInNewContext", operation!("vmRunInNewContext")),
        ("runInThisContext", operation!("vmRunInThisContext")),
        ("isContext", operation!("vmIsContext")),
        ("compileFunction", operation!("vmCompileFunction")),
        ("measureMemory", operation!("vmMeasureMemory")),
    ] {
        // Ordinary functions in Node, so `new` applies them too.
        let function = c.host_constructor_named(function, name)?;
        c.assign_named_property_rooted(module, name, function)?;
    }
    let constants = constants(c)?;
    c.assign_named_property_rooted(module, "constants", constants)?;
    Ok(module)
}
