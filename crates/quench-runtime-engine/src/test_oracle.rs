//! The one differential oracle: a program runs in the interpreter and in a tier, and the two
//! must end alike (printed lines, completion or exception, the `answer` global). The tier's own
//! `TierEvents` must also show that it engaged: a tier that never ran agrees with anything.

use quench_runtime::test_host::TestHost;
use quench_runtime::vm::Vm;
use quench_runtime::vm::tier_events::{Event, TierEvents};
use quench_runtime::vm::tier_policy::TierRows;
use quench_runtime::{DepthCap, Engine, ExecutionMode, ResidualProgram, Value};
use std::{cell::RefCell, rc::Rc};

/// The tier a run is held to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Tier {
    /// `--b-jit`: stencil bodies.
    BJit,
    /// `--u-jit`: Cranelift bodies.
    UJit,
    /// Both tiers, as a process runs by default.
    Full,
}

impl Tier {
    pub(crate) fn cap(self) -> DepthCap {
        match self {
            Self::BJit => DepthCap::B_JIT,
            Self::UJit => DepthCap::U_JIT,
            Self::Full => DepthCap::DEFAULT,
        }
    }
}

/// What the tier must have done: at least `completed` bodies ending their activation, and at
/// most `leaves` runs leaving a body.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Expect {
    pub(crate) completed: u64,
    pub(crate) leaves: u64,
}

impl Expect {
    /// Engaged, however its runs ended.
    pub(crate) const ENGAGED: Self = Self {
        completed: 0,
        leaves: u64::MAX,
    };
}

/// How a run ended, which two tiers must share.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) printed: Vec<String>,
    pub(crate) completion: Result<(), String>,
    pub(crate) answer: Option<u64>,
}

impl Outcome {
    /// The `answer` global as a Number, whatever its representation (an int32 or a double).
    pub(crate) fn answer_number(&self) -> Option<f64> {
        self.answer.map(Value::from_bits).and_then(Value::as_number)
    }
}

/// A run's outcome and what its VM's tiers did.
pub(crate) struct Run {
    pub(crate) outcome: Outcome,
    pub(crate) events: TierEvents,
}

impl Run {
    /// Loop regions that ran published code, entered or left.
    pub(crate) fn regions(&self) -> u64 {
        self.events.count(Event::OsrEntered) + self.events.count(Event::OsrLeft)
    }
}

/// `source` run after the global scripts `scripts` (source and name) in one realm, in `mode`
/// under `jit`, over the floor rows, which admit every eligible compile.
pub(crate) fn run(
    source: &str,
    scripts: &[(&str, &str)],
    mode: ExecutionMode,
    jit: DepthCap,
) -> Run {
    let program = Engine::specialize(source, "oracle.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::with_tier_rows(TestHost::writing_to(output.clone()), TierRows::Floor);
    vm.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    quench_runtime::vm::engine_calls::EngineVm::set_execution_mode(&mut vm, mode);
    vm.programs.enable_js_lane_methods();
    let completion = quench_runtime::jit_mode::with_mode(jit, || {
        if scripts.is_empty() {
            quench_runtime::test_support::execute(&mut vm, &program).map(drop)
        } else {
            quench_runtime::test_support::execute_after_scripts(&mut vm, scripts, &program)
                .map(drop)
        }
    })
    .map_err(|error| format!("{error:?}"));
    let atom = vm.intern_atom("answer");
    let answer = vm.own_property(vm.realm.globals, atom).map(Value::to_bits);
    let printed = output.borrow().clone();
    Run {
        outcome: Outcome {
            printed,
            completion,
            answer,
        },
        events: vm.tier_events().clone(),
    }
}

/// Runs `source` after `scripts` in the interpreter and under `tier`, asserts that the outcomes
/// agree and that the tier engaged as `expect` says; the tier's run.
pub(crate) fn assert_tier_agrees_after(
    scripts: &[(&str, &str)],
    source: &str,
    tier: Tier,
    expect: Expect,
) -> Run {
    let compiled = assert_outcomes_agree_after(scripts, source, tier);
    let events = &compiled.events;
    assert!(
        events.count(Event::Entered) > 0 || compiled.regions() > 0,
        "{tier:?} did not engage: no body or region ran: {events:?}"
    );
    assert!(
        events.count(Event::Completed) >= expect.completed,
        "{tier:?}: {expect:?} not met: {events:?}"
    );
    assert!(
        events.leaves() <= expect.leaves,
        "{tier:?}: {expect:?} not met: {events:?}"
    );
    compiled
}

/// Runs `source` after `scripts` in the interpreter and under `tier`, and asserts that the
/// outcomes agree, whatever the tier ran; the tier's run. A program whose point is its semantics,
/// not a tier's engagement, is held to this alone.
pub(crate) fn assert_outcomes_agree_after(
    scripts: &[(&str, &str)],
    source: &str,
    tier: Tier,
) -> Run {
    let interpreted = run(source, scripts, ExecutionMode::Interpreted, DepthCap::DEFAULT);
    let compiled = run(source, scripts, ExecutionMode::Compiled, tier.cap());
    assert_eq!(
        compiled.outcome, interpreted.outcome,
        "{tier:?} ended unlike the interpreter"
    );
    compiled
}

/// `assert_tier_agrees_after` of `source` alone.
pub(crate) fn assert_tier_agrees(source: &str, tier: Tier, expect: Expect) -> Run {
    assert_tier_agrees_after(&[], source, tier, expect)
}

/// How a program is compiled and run, for `assert_output` and `printed_runs`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Form {
    /// `Engine::specialize`, interpreted.
    Specialized,
    /// `Engine::specialize_unspecialized`, interpreted.
    Unspecialized,
    /// `Engine::specialize`, under the compiled execution mode.
    Compiled,
    /// `Engine::specialize`, under the compiled execution mode with lane bodies enabled.
    CompiledLanes,
    /// `Engine::specialize`, with the JIT off.
    NoJit,
    /// Both compile forms, each written to a binary, read back, and run from the decoded copy.
    BinaryRoundTrip,
}

/// Both compile forms, each interpreted.
pub(crate) const BOTH_FORMS: &[Form] = &[Form::Specialized, Form::Unspecialized];
/// Both compile forms, each run as built and again after a binary round trip.
pub(crate) const PROGRAM_FORMS: &[Form] = &[
    Form::Specialized,
    Form::Unspecialized,
    Form::BinaryRoundTrip,
];

/// Writes `program` to a temp file named after `name`, reads it back, and removes the file.
pub(crate) fn binary_round_trip(program: &ResidualProgram, name: &str) -> ResidualProgram {
    let path = std::env::temp_dir().join(format!("quench-{name}-{}", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    decoded
}

/// What `program` prints in a fresh VM under `mode` (the default when `None`), with lane bodies
/// enabled when `lane_methods`.
fn printed_by(
    program: &ResidualProgram,
    mode: Option<ExecutionMode>,
    lane_methods: bool,
) -> Vec<String> {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    if let Some(mode) = mode {
        vm.set_execution_mode(mode);
    }
    if lane_methods {
        vm.programs.enable_js_lane_methods();
    }
    vm.execute(program).unwrap();
    output.borrow().clone()
}

impl Form {
    /// The form a fixture's `// forms:` name stands for: the variant's name.
    pub(crate) fn named(name: &str) -> Option<Self> {
        [
            Self::Specialized,
            Self::Unspecialized,
            Self::Compiled,
            Self::CompiledLanes,
            Self::NoJit,
            Self::BinaryRoundTrip,
        ]
        .into_iter()
        .find(|form| format!("{form:?}") == name)
    }

    /// What each run of `source` in this form prints: one run, or two for a binary round trip.
    fn printed(self, source: &str, file: &str) -> Vec<Vec<String>> {
        let specialized = || Engine::specialize(source, file).unwrap();
        match self {
            Self::Specialized => vec![printed_by(&specialized(), None, false)],
            Self::Unspecialized => {
                let program = Engine::specialize_unspecialized(source, file).unwrap();
                vec![printed_by(&program, None, false)]
            }
            Self::Compiled => vec![printed_by(
                &specialized(),
                Some(ExecutionMode::Compiled),
                false,
            )],
            Self::CompiledLanes => vec![printed_by(
                &specialized(),
                Some(ExecutionMode::Compiled),
                true,
            )],
            Self::NoJit => {
                let program = specialized();
                vec![quench_runtime::jit_mode::with_mode(
                    DepthCap::NO_JIT,
                    || printed_by(&program, None, false),
                )]
            }
            Self::BinaryRoundTrip => [
                Engine::specialize as fn(&str, &str) -> _,
                Engine::specialize_unspecialized,
            ]
            .map(|compile| {
                let program = compile(source, file).unwrap();
                printed_by(&binary_round_trip(&program, file), None, false)
            })
            .to_vec(),
        }
    }
}

/// What each run of `source` in `forms` prints, in order.
pub(crate) fn printed_runs(source: &str, file: &str, forms: &[Form]) -> Vec<Vec<String>> {
    forms
        .iter()
        .flat_map(|form| form.printed(source, file))
        .collect()
}

/// Runs `source` in each of `forms`: every run must print `expected`.
pub(crate) fn assert_output(source: &str, file: &str, expected: &[&str], forms: &[Form]) {
    for form in forms {
        for lines in form.printed(source, file) {
            assert_eq!(lines, expected, "{form:?}");
        }
    }
}
