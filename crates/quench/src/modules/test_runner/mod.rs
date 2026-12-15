//! `node:test`: the test tree, its contexts and its reporters, owned by Rust.
//!
//! Registration builds a tree of [`Node`]s; [`run`] drives each through Node's test
//! lifecycle (hooks, body, subtests) as promise reactions settle; a finished top-level
//! test becomes a [`report::TestReport`] the selected reporter renders.
pub(crate) mod assertions;
pub(crate) mod cli;
#[path = "contexts.rs"]
mod contexts;
#[path = "exports.rs"]
mod exports;
mod failure;
pub(crate) mod mock;
#[path = "registration.rs"]
mod registration;
pub(crate) mod report;
pub(crate) mod reporters;
pub(crate) mod run;
pub(crate) mod wait_for;

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, get, node_state};
use quench_runtime::{HostFunctionId, RootId, RootedError};
use std::time::Instant;

use contexts::context;
pub(crate) use contexts::{
    context_get, context_hook, diagnostic, directive, illegal_constructor, plan, run_only, subtest,
};
use exports::bootstrap;
pub(crate) use exports::{module, root_mock, run_deliver, run_files, run_read};
use registration::{add_hook, create};
pub(crate) use registration::{global_hook, register};

pub(crate) type NodeId = usize;

/// `test(name, options, body)`: the position of the body.
const BODY_ARGUMENT: usize = 2;
/// The tree's root (`<root>`), created with the harness.
const ROOT: NodeId = 0;
/// The internal slot naming the node a TestContext or SuiteContext belongs to.
const NODE_SLOT: &str = "\0quench:test:node";
/// Node's `TIMEOUT_MAX`, the largest timer delay.
const TIMEOUT_MAX_MS: f64 = crate::modules::timers_shared_vm::MAX_TIMER_DELAY_MS as f64;
/// Node's message for `only` without `--test-only`.
const ONLY_WARNING: &str = "'only' and 'runOnly' require the --test-only command-line option.";
/// The name of a test with neither a name nor a named body.
const ANONYMOUS_NAME: &str = "<anonymous>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Root,
    Suite,
    Test,
}

/// What a registration function creates and the option it forces (`test.skip`, `it.only`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Override {
    None,
    Skip,
    Todo,
    Only,
}

/// The registration functions `node:test` exports: (data tag, created kind, override).
const FACTORIES: [(&str, Kind, Override); 8] = [
    ("test", Kind::Test, Override::None),
    ("test.skip", Kind::Test, Override::Skip),
    ("test.todo", Kind::Test, Override::Todo),
    ("test.only", Kind::Test, Override::Only),
    ("suite", Kind::Suite, Override::None),
    ("suite.skip", Kind::Suite, Override::Skip),
    ("suite.todo", Kind::Suite, Override::Todo),
    ("suite.only", Kind::Suite, Override::Only),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HookKind {
    Before,
    After,
    BeforeEach,
    AfterEach,
}

const HOOKS: [(&str, HookKind); 4] = [
    ("before", HookKind::Before),
    ("after", HookKind::After),
    ("beforeEach", HookKind::BeforeEach),
    ("afterEach", HookKind::AfterEach),
];

#[derive(Default)]
pub(crate) struct Hooks {
    before: Vec<RootId>,
    after: Vec<RootId>,
    before_each: Vec<RootId>,
    after_each: Vec<RootId>,
}

impl Hooks {
    fn list(&self, kind: HookKind) -> &[RootId] {
        match kind {
            HookKind::Before => &self.before,
            HookKind::After => &self.after,
            HookKind::BeforeEach => &self.before_each,
            HookKind::AfterEach => &self.after_each,
        }
    }

    fn list_mut(&mut self, kind: HookKind) -> &mut Vec<RootId> {
        match kind {
            HookKind::Before => &mut self.before,
            HookKind::After => &mut self.after,
            HookKind::BeforeEach => &mut self.before_each,
            HookKind::AfterEach => &mut self.after_each,
        }
    }
}

pub(crate) struct Node {
    parent: Option<NodeId>,
    name: String,
    kind: Kind,
    nesting: usize,
    number: usize,
    body: Option<RootId>,
    directive: Option<report::Directive>,
    location: Option<report::Location>,
    hooks: Hooks,
    children: Vec<NodeId>,
    /// Children started so far; they run one at a time, in registration order.
    started_children: usize,
    /// Children given a test number: those started and not filtered out.
    numbered_children: usize,
    only: bool,
    /// Node's `runOnlySubtests`: only children marked `only` run (under `--test-only`).
    run_only: bool,
    /// Node's `hasOnlyTests`: a descendant is marked `only`.
    has_only: bool,
    /// Filtered out by `--test-only`: never run or reported.
    filtered: bool,
    running_child: Option<NodeId>,
    step: run::Step,
    /// Identifies the settlement this node awaits; a stale reaction carries an older one.
    awaiting: u32,
    ran_before: bool,
    started: Option<Instant>,
    duration_ms: f64,
    failure: Option<report::Failure>,
    context: Option<RootId>,
    completion: Option<RootId>,
    build: Option<RootId>,
    before_pending: Option<RootId>,
    timeout: Option<f64>,
    timer: Option<RootId>,
    diagnostics: Vec<String>,
    plan: Option<usize>,
    assertions: usize,
    assert: Option<RootId>,
    mock: Option<RootId>,
    signal: Option<RootId>,
}

impl Node {
    fn new(parent: Option<NodeId>, name: String, kind: Kind, nesting: usize) -> Self {
        Self {
            parent,
            name,
            kind,
            nesting,
            number: 0,
            body: None,
            directive: None,
            location: None,
            hooks: Hooks::default(),
            children: Vec::new(),
            started_children: 0,
            numbered_children: 0,
            only: false,
            run_only: false,
            has_only: false,
            filtered: false,
            running_child: None,
            step: run::Step::Pending,
            awaiting: 0,
            ran_before: false,
            started: None,
            duration_ms: 0.0,
            failure: None,
            context: None,
            completion: None,
            build: None,
            before_pending: None,
            timeout: None,
            timer: None,
            diagnostics: Vec::new(),
            plan: None,
            assertions: 0,
            assert: None,
            mock: None,
            signal: None,
        }
    }

    fn skipped(&self) -> bool {
        matches!(self.directive, Some(report::Directive::Skip(_)))
    }

    fn todo(&self) -> bool {
        matches!(self.directive, Some(report::Directive::Todo(_)))
    }
}

/// Where completed reports go: rendered here, or streamed to a `--test` coordinator.
pub(crate) enum Output {
    Render(report::Reporter),
    Stream,
}

/// One realm's harness (Node's `globalRoot` and its reporter).
#[derive(Default)]
pub(crate) struct State {
    tree: Vec<Node>,
    output: Option<Output>,
    /// Nodes whose bodies are running synchronously: where `test()` and hooks register.
    building: Vec<NodeId>,
    started: Option<Instant>,
    test_prototype: Option<RootId>,
    suite_prototype: Option<RootId>,
    tracker_prototype: Option<RootId>,
    root_mock: Option<RootId>,
    only_filter: bool,
    /// Set once the event loop drained: the root stops waiting for more tests.
    draining: bool,
}

fn with_state<T>(c: &mut Context<'_>, f: impl FnOnce(&mut State) -> T) -> T {
    let shared = node_state(c);
    let mut shared = shared.borrow_mut();
    f(&mut shared.modules.node_test)
}

fn function(
    c: &mut Context<'_>,
    operation: HostFunctionId,
    name: &str,
    data: RootId,
) -> Result<RootId, RootedError> {
    c.host_function_named_with_data(operation, name, data)
}

fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
) -> Result<(), RootedError> {
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    let yes = c.boolean(true);
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("configurable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let key = c.string_rooted(name);
    c.define_property_descriptor_rooted(target, key, descriptor)?;
    Ok(())
}

fn node_of(c: &mut Context<'_>, object: RootId) -> Result<Option<NodeId>, RootedError> {
    Ok(crate::modules::private_slots::read(c, object, NODE_SLOT)?
        .and_then(|slot| c.rooted_value(slot))
        .and_then(|value| value.as_number())
        .map(|value| value as NodeId))
}

fn data_text(c: &mut Context<'_>) -> Result<String, RootedError> {
    let data = c.host_function_data()?;
    c.to_string(data)
}

fn is_callable(c: &mut Context<'_>, value: Option<RootId>) -> Result<Option<RootId>, RootedError> {
    match value {
        Some(value) if c.is_callable_rooted(value)? => Ok(Some(value)),
        _ => Ok(None),
    }
}
