//! Registration: `test(...)` and its forms add a node under the building node, and global
//! hooks attach to the building node or the root. Node's argument shapes and option reads
//! are decided here, in Node's order.
use super::*;

/// A registration's arguments as Node reads them, with the body already retained when it runs.
struct Declaration {
    name: String,
    body: Option<RootId>,
    skip: Option<String>,
    todo: Option<String>,
    only: bool,
    timeout: Option<f64>,
    plan: Option<usize>,
}

/// What a node inherits from its parent, and the `--test-only` state of the file.
struct Inherited {
    kind: Kind,
    todo: bool,
    timeout: Option<f64>,
    run_only: bool,
    nesting: usize,
    only_filter: bool,
}

/// `test([name][, options][, fn])` and its `describe`/`skip`/`todo`/`only` forms.
pub(crate) fn register(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let tag = data_text(c)?;
    let (_, kind, forced) = FACTORIES
        .into_iter()
        .find(|(name, _, _)| *name == tag)
        .ok_or_else(|| RootedError::host("unknown node:test factory"))?;
    bootstrap(c)?;
    let parent = with_state(c, |state| state.building.last().copied()).unwrap_or(ROOT);
    create(c, parent, kind, forced, args)
}

/// `createSubtest`: a node under `parent` from `(name, options, fn)`.
pub(super) fn create(
    c: &mut Context<'_>,
    parent: NodeId,
    kind: Kind,
    forced: Override,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let location = source_location(c);
    let declared = declaration(c, args, forced)?;
    let inherited = inherited_facts(c, parent);
    let mut node = Node::new(Some(parent), declared.name, kind, inherited.nesting);
    node.location = location;
    node.body = declared.body;
    node.plan = declared.plan;
    node.timeout = declared.timeout.or(inherited.timeout);
    node.directive = directive_of(declared.skip, declared.todo, inherited.todo);
    node.only = declared.only;
    if (declared.only || inherited.run_only) && !inherited.only_filter {
        node.diagnostics.push(ONLY_WARNING.to_owned());
    }
    mark_only(c, parent, declared.only, inherited.only_filter);
    let completion = c.pending_promise_rooted()?;
    node.completion = Some(c.retain(completion)?);
    let id = with_state(c, |state| {
        let id = state.tree.len();
        state.tree.push(node);
        state.tree[parent].children.push(id);
        id
    });
    if kind == Kind::Suite {
        run::build_suite(c, id)?;
    }
    settle_registration(c, parent, inherited.kind, completion)
}

/// The call site of the registration: the caller's frame.
fn source_location(c: &mut Context<'_>) -> Option<report::Location> {
    c.source_stack_frames(1)
        .into_iter()
        .next()
        .map(|frame| report::Location {
            file: frame
                .script_name
                .strip_prefix("file://")
                .map(str::to_owned)
                .unwrap_or(frame.script_name),
            line: frame.line_number,
            column: frame.column_number,
        })
}

fn declaration(
    c: &mut Context<'_>,
    args: &[RootId],
    forced: Override,
) -> Result<Declaration, RootedError> {
    let (name, options, body) = name_and_body(c, args)?;
    let (skip, todo, only) = directives(c, options, forced)?;
    let timeout = timeout_option(c, options)?;
    let plan = plan_option(c, options)?;
    let body = retained_body(c, body, skip.is_some())?;
    Ok(Declaration {
        name,
        body,
        skip,
        todo,
        only,
        timeout,
        plan,
    })
}

/// The name, the options object and the body, from Node's argument shapes.
fn name_and_body(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(String, Option<RootId>, Option<RootId>), RootedError> {
    let (name, options, body) = split_arguments(c, args)?;
    let name = match name {
        Some(name) => c.string_text(name)?,
        None => None,
    };
    let options = match options {
        Some(options) if c.is_object_rooted(options)? => Some(options),
        _ => None,
    };
    let body = is_callable(c, body)?;
    Ok((node_name(c, name, body)?, options, body))
}

/// Node's argument shapes: `(fn)`, `(options, fn)`, `(name, fn)` or `(name, options, fn)`.
fn split_arguments(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<(Option<RootId>, Option<RootId>, Option<RootId>), RootedError> {
    let argument = |index: usize| args.get(index).copied();
    Ok(match (argument(0), argument(1), argument(BODY_ARGUMENT)) {
        (Some(name), _, _) if c.is_callable_rooted(name)? => (None, None, Some(name)),
        (Some(options), body, _) if c.is_object_rooted(options)? => (None, Some(options), body),
        (name, Some(body), _) if c.is_callable_rooted(body)? => (name, None, Some(body)),
        (name, options, body) => (name, options, body),
    })
}

/// The test's name: the given text when non-empty, else the body's own name, else
/// `<anonymous>`.
fn node_name(
    c: &mut Context<'_>,
    name: Option<String>,
    body: Option<RootId>,
) -> Result<String, RootedError> {
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        return Ok(name);
    }
    let Some(body) = body else {
        return Ok(ANONYMOUS_NAME.to_owned());
    };
    let value = get(c, body, "name")?;
    Ok(c.string_text(value)?
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| ANONYMOUS_NAME.to_owned()))
}

/// `skip`, `todo` and `only`, where the override of the registration function forces them.
fn directives(
    c: &mut Context<'_>,
    options: Option<RootId>,
    forced: Override,
) -> Result<(Option<String>, Option<String>, bool), RootedError> {
    let skip = option_value(c, options, "skip")?;
    let skip = directive_message(c, skip, forced == Override::Skip)?;
    let todo = option_value(c, options, "todo")?;
    let todo = directive_message(c, todo, forced == Override::Todo)?;
    let only = option_value(c, options, "only")?;
    let only = forced == Override::Only
        || match only {
            Some(only) => c.truthy_rooted(only)?,
            None => false,
        };
    Ok((skip, todo, only))
}

/// The message of a truthy `skip` or `todo` option, else the forced message, if any.
fn directive_message(
    c: &mut Context<'_>,
    value: Option<RootId>,
    forced: bool,
) -> Result<Option<String>, RootedError> {
    let given = match value {
        Some(value) if c.truthy_rooted(value)? => Some(c.string_text(value)?.unwrap_or_default()),
        _ => None,
    };
    Ok(given.or_else(|| forced.then(String::new)))
}

fn directive_of(
    skip: Option<String>,
    todo: Option<String>,
    parent_todo: bool,
) -> Option<report::Directive> {
    match (skip, todo) {
        (Some(message), _) => Some(report::Directive::Skip(message)),
        (None, Some(message)) => Some(report::Directive::Todo(message)),
        (None, None) if parent_todo => Some(report::Directive::Todo(String::new())),
        (None, None) => None,
    }
}

/// The `timeout` option: a number in Node's range, or `None` when absent or infinite.
fn timeout_option(
    c: &mut Context<'_>,
    options: Option<RootId>,
) -> Result<Option<f64>, RootedError> {
    let Some(timeout) = option_value(c, options, "timeout")? else {
        return Ok(None);
    };
    Ok(validated_timeout(c, timeout)?.filter(|timeout| timeout.is_finite()))
}

fn validated_timeout(c: &mut Context<'_>, timeout: RootId) -> Result<Option<f64>, RootedError> {
    match c.rooted_value(timeout).and_then(|value| value.as_number()) {
        Some(milliseconds)
            if (0.0..=TIMEOUT_MAX_MS).contains(&milliseconds) || milliseconds == f64::INFINITY =>
        {
            Ok(Some(milliseconds))
        }
        Some(_) => Err(timeout_out_of_range(c, timeout)?),
        None => Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            timeout,
            "options.timeout",
            "number",
        )?),
    }
}

/// The RangeError Node throws for a `timeout` outside `[0, TIMEOUT_MAX_MS]`.
fn timeout_out_of_range(c: &mut Context<'_>, timeout: RootId) -> Result<RootedError, RootedError> {
    let received = crate::modules::util_shared_vm::range_error_received(c, timeout)?;
    let message = format!(
        "The value of \"options.timeout\" is out of range. It must be >= 0 && <= {TIMEOUT_MAX_MS}. Received {received}"
    );
    let error = c.range_error_rooted(&message)?;
    crate::modules::node_errors_shared_vm::decorate_range_error(
        c,
        error,
        crate::modules::codes::OUT_OF_RANGE,
    )?;
    Ok(c.throw(error))
}

/// The `plan` option as a count; a non-number leaves the test without a plan.
fn plan_option(c: &mut Context<'_>, options: Option<RootId>) -> Result<Option<usize>, RootedError> {
    let plan = option_value(c, options, "plan")?;
    Ok(match plan {
        Some(plan) => c
            .rooted_value(plan)
            .and_then(|value| value.as_number())
            .map(|count| count as usize),
        None => None,
    })
}

/// The body, retained for later runs unless the test is skipped and never runs it.
fn retained_body(
    c: &mut Context<'_>,
    body: Option<RootId>,
    skipped: bool,
) -> Result<Option<RootId>, RootedError> {
    match body {
        Some(body) if !skipped => Ok(Some(c.retain(body)?)),
        _ => Ok(None),
    }
}

/// An option's value; `None` when the options object is absent or the property is undefined.
fn option_value(
    c: &mut Context<'_>,
    options: Option<RootId>,
    key: &str,
) -> Result<Option<RootId>, RootedError> {
    match options {
        Some(options) => {
            let value = get(c, options, key)?;
            Ok((!c
                .rooted_value(value)
                .is_some_and(|value| value.is_undefined()))
            .then_some(value))
        }
        None => Ok(None),
    }
}

fn inherited_facts(c: &mut Context<'_>, parent: NodeId) -> Inherited {
    with_state(c, |state| {
        let node = &state.tree[parent];
        let nesting = if node.kind == Kind::Root {
            0
        } else {
            node.nesting + 1
        };
        Inherited {
            kind: node.kind,
            todo: node.todo(),
            timeout: node.timeout,
            run_only: node.run_only,
            nesting,
            only_filter: state.only_filter,
        }
    })
}

/// `only` under `--test-only`: the parent runs only its `only` children, and each ancestor
/// that does not yet know of one is marked as having an `only` descendant.
fn mark_only(c: &mut Context<'_>, parent: NodeId, only: bool, only_filter: bool) {
    if only && only_filter {
        with_state(c, |state| {
            state.tree[parent].run_only = true;
            if parent == ROOT || state.tree[parent].started.is_none() {
                let mut ancestor = Some(parent);
                while let Some(current) = ancestor.filter(|current| !state.tree[*current].has_only)
                {
                    state.tree[current].has_only = true;
                    ancestor = state.tree[current].parent;
                }
            }
        });
    }
}

/// What a registration returns, and what runs next: a suite's resolved promise, or the
/// scheduler of the root or of the test that is running.
fn settle_registration(
    c: &mut Context<'_>,
    parent: NodeId,
    parent_kind: Kind,
    completion: RootId,
) -> Result<RootId, RootedError> {
    match parent_kind {
        Kind::Suite => {
            let undefined = c.undefined();
            let resolved = c.pending_promise_rooted()?;
            c.resolve_promise_rooted(resolved, undefined)?;
            Ok(resolved)
        }
        Kind::Root => {
            run::schedule(c, ROOT)?;
            Ok(completion)
        }
        Kind::Test => {
            run::pump(c, parent)?;
            Ok(completion)
        }
    }
}

/// A global `before`/`after`/`beforeEach`/`afterEach`: a hook of the building node or root.
pub(crate) fn global_hook(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    bootstrap(c)?;
    let owner = with_state(c, |state| state.building.last().copied()).unwrap_or(ROOT);
    add_hook(c, owner, args)
}

pub(super) fn add_hook(
    c: &mut Context<'_>,
    owner: NodeId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let name = data_text(c)?;
    let kind = HOOKS
        .iter()
        .find(|(hook, _)| *hook == name)
        .map(|(_, kind)| *kind)
        .ok_or_else(|| RootedError::host("unknown node:test hook"))?;
    let undefined = c.undefined();
    let candidate = args.first().copied().unwrap_or(undefined);
    let Some(hook) = is_callable(c, Some(candidate))? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, candidate, "fn", "function",
        )?);
    };
    let started = with_state(c, |state| {
        let node = &state.tree[owner];
        node.kind == Kind::Root || node.started.is_some() && node.kind == Kind::Test
    });
    if kind == HookKind::Before && started {
        run::run_before_now(c, owner, hook)?;
        return Ok(c.undefined());
    }
    let hook = c.retain(hook)?;
    with_state(c, |state| state.tree[owner].hooks.list_mut(kind).push(hook));
    Ok(c.undefined())
}
