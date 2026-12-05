//! The `vm` run conveniences and `createScript`: a `Script` made from the code, then run.
use super::args::{OPTIONS_INDEX, kind};
use super::context::new_context;
use super::script::{script_class, script_run_in_context, script_run_in_this_context};
use super::*;
use crate::modules::contextify_shared_vm as contextify;
use crate::modules::js::{Context, arg};
use quench_runtime::{RootId, RootedError, ValueType};

fn new_script(c: &mut Context<'_>, code: RootId, options: RootId) -> Result<RootId, RootedError> {
    let class = script_class(c)?;
    c.construct_rooted(class, class, &[code, options])
}

/// `vm.createScript(code, options)`.
pub(crate) fn create_script(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = arg(c, args, 0);
    let options = arg(c, args, 1);
    new_script(c, code, options)
}

/// The run options of a `run*` call: a filename string runs with default options.
fn run_options(c: &mut Context<'_>, options: RootId) -> RootId {
    if kind(c, options) == ValueType::String {
        c.undefined()
    } else {
        options
    }
}

/// `vm.runInThisContext(code, options)`.
pub(crate) fn run_in_this_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = arg(c, args, 0);
    let options = arg(c, args, 1);
    let script = new_script(c, code, options)?;
    let options = run_options(c, options);
    script_run_in_this_context(c, script, &[options])
}

/// `vm.runInContext(code, contextifiedObject, options)`.
pub(crate) fn run_in_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = arg(c, args, 0);
    let context = arg(c, args, 1);
    let options = arg(c, args, OPTIONS_INDEX);
    contextify::context_record(c, context)?;
    let script = new_script(c, code, options)?;
    let options = run_options(c, options);
    script_run_in_context(c, script, &[context, options])
}

/// `vm.runInNewContext(code, contextObject, options)`.
pub(crate) fn run_in_new_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let code = arg(c, args, 0);
    let sandbox = arg(c, args, 1);
    let options = arg(c, args, OPTIONS_INDEX);
    let context = new_context(c, sandbox, options)?;
    let script = new_script(c, code, options)?;
    let options = run_options(c, options);
    script_run_in_context(c, script, &[context, options])
}
