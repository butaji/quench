//! Shared-VM worker adapter for the inventory-driven compatibility runner.

use quench_stack::verdict::Verdict;
use quench::shared_run::{execute_shared, EntryGoal, SharedCompletion, SharedInput};
use std::path::Path;

pub fn run_file(path: &Path) -> Verdict {
    run_shared_file(path, file_entry_goal(path))
}

fn file_entry_goal(path: &Path) -> EntryGoal {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("mjs") => EntryGoal::Node,
        _ => EntryGoal::CommonJs,
    }
}

fn run_shared_file(path: &Path, goal: EntryGoal) -> Verdict {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            return Verdict::Fail {
                reason: format!("read {}: {error}", path.display()),
            };
        }
    };
    let executable = match quench::shared_run::executable_path() {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(error) => {
            return Verdict::Fail {
                reason: format!("resolve shared worker executable: {error}"),
            };
        }
    };
    let script = path.to_string_lossy().into_owned();
    match execute_shared(
        SharedInput::File {
            path: path.to_path_buf(),
            exec_argv: crate::fixture_metadata::fixture_flags(&source),
            goal,
        },
        vec![executable, script],
    ) {
        Ok(SharedCompletion::Completed) => Verdict::Pass,
        Ok(SharedCompletion::PendingTopLevelAwait) => Verdict::Fail {
            reason: "shared VM has unsettled top-level await (exit status 13)".into(),
        },
        Ok(SharedCompletion::GuestExit { code }) => Verdict::GuestExit { code },
        Err(reason) => Verdict::Fail { reason },
    }
}
