//! The report's output: each finished test's line, and the root's summary and exit code.
use super::super::report::{Counters, TestReport};
use super::*;

fn report_of(state: &State, id: NodeId) -> TestReport {
    let node = &state.tree[id];
    TestReport {
        name: node.name.clone(),
        nesting: node.nesting,
        number: node.number,
        kind: if node.kind == Kind::Suite {
            super::super::report::Kind::Suite
        } else {
            super::super::report::Kind::Test
        },
        directive: node.directive.clone(),
        passed: node.failure.is_none(),
        cancelled: node.step.is_cancelled(),
        duration_ms: node.duration_ms,
        location: node.location.clone(),
        failure: node.failure.clone(),
        children: node
            .children
            .iter()
            .filter(|child| state.tree[**child].step.is_finished() && !state.tree[**child].filtered)
            .map(|child| report_of(state, *child))
            .collect(),
        diagnostics: node.diagnostics.clone(),
    }
}

fn write(c: &mut Context<'_>, text: &str) -> Result<(), RootedError> {
    if text.is_empty() {
        return Ok(());
    }
    let process = super::super::exports::process(c)?;
    let stdout = get(c, process, "stdout")?;
    let write = get(c, stdout, "write")?;
    let text = c.string_rooted(text);
    c.call_rooted(write, stdout, &[text])?;
    Ok(())
}

/// Print one finished test's report line.
pub(super) fn report(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let text = with_state(c, |state| {
        let test = report_of(state, id);
        match state.output.as_mut() {
            Some(Output::Render(reporter)) => reporter.test(&test),
            Some(Output::Stream) => super::super::cli::stream_line(&test),
            None => String::new(),
        }
    });
    write(c, &text)
}

/// The root's end: Node's plan, counters and (for spec) failing tests, and the exit code.
pub(super) fn summarize(c: &mut Context<'_>) -> Result<(), RootedError> {
    let (text, success) = with_state(c, |state| {
        let duration = state.started.map_or(0.0, |started| {
            started.elapsed().as_secs_f64() * MILLISECONDS_PER_SECOND
        });
        let diagnostics = state.tree[ROOT].diagnostics.clone();
        let root_failed = state.tree[ROOT].failure.is_some();
        match state.output.as_mut() {
            Some(Output::Render(reporter)) => {
                let text = reporter.summary(&diagnostics, duration);
                (text, reporter.counters().success() && !root_failed)
            }
            _ => {
                let mut counters = Counters::default();
                for child in state.tree[ROOT]
                    .children
                    .iter()
                    .filter(|child| !state.tree[**child].filtered)
                {
                    counters.count(&report_of(state, *child));
                }
                (String::new(), counters.success() && !root_failed)
            }
        }
    });
    write(c, &text)?;
    if !success {
        let process = super::super::exports::process(c)?;
        let code = c.number(FAILURE_EXIT_CODE);
        let key = c.string_rooted("exitCode");
        c.set_property_rooted(process, key, code, process)?;
    }
    Ok(())
}
