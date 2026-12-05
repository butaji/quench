//! Opt-in hot module replacement (`--hmr`).
//!
//! The host records the application's loaded module graph, polls its source files, and on
//! a stable edit replaces each changed module in place when the module or every importer
//! accepted it (`module.hot` / `import.meta.hot`). An edit nobody accepted, a removed file,
//! or package metadata restarts the process with the same arguments. Modules load through
//! the ordinary CommonJS and ES module paths, so TypeScript reloads with the same type
//! stripping as a first load.

#[path = "hmr/accept.rs"]
mod accept;
#[path = "hmr/apply.rs"]
mod apply;
#[path = "hmr/graph.rs"]
mod graph;
#[path = "hmr/hot.rs"]
mod hot;
#[path = "hmr/object.rs"]
mod object;
#[path = "hmr/watch.rs"]
mod watch;

pub(crate) use accept::{AcceptPlan, ModuleSystem, accept_plan, rejected};
pub(crate) use apply::{apply_operation, invoke_accept_callbacks, poll};
pub(crate) use graph::{HmrState, with_state};
pub(crate) use hot::{
    create_hot, dispose, hot_accept, hot_decline, hot_dispose, hot_invalidate,
    initialize_import_meta, set_active, set_data,
};

/// The CLI switch that enables this module.
pub(crate) const FLAG: &str = "--hmr";

/// One accepting callback and the namespace shape its registration asked for.
pub(crate) type AcceptCallback = quench_runtime::ModuleAcceptCallback;

/// Whether `exec_argv` opts into HMR.
pub(crate) fn requested(exec_argv: &[String]) -> bool {
    exec_argv.iter().any(|argument| argument == FLAG)
}

#[cfg(test)]
mod tests {
    use super::watch::{POLL_INTERVAL, STABLE_INTERVAL, Update};
    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;

    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("quench-hmr-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn importers_are_derived_from_forward_edges() {
        let directory = scratch("graph");
        let (entry, dependency) = (directory.join("main.js"), directory.join("dep.js"));
        let mut state = HmrState::new(entry.clone());
        state.record_dependency(&entry, &dependency, Some("./dep.js"));
        state.record_dependency(&dependency, &dependency, Some("./dep.js"));
        assert_eq!(
            state.importers(&dependency),
            vec![(entry.clone(), vec!["./dep.js".to_owned()])]
        );
        assert!(state.importers(&entry).is_empty());
        let taken = state.take_dependencies(&entry);
        assert!(state.importers(&dependency).is_empty());
        state.restore_dependencies(&entry, taken);
        assert_eq!(state.importers(&dependency).len(), 1);
    }

    #[test]
    fn edits_are_reported_once_stable_and_only_when_content_changes() {
        let directory = scratch("poll");
        let source = directory.join("main.js");
        std::fs::write(&source, "1").unwrap();
        let mut state = HmrState::new(source.clone());
        let start = Instant::now();
        assert!(state.poll(start).is_none());
        std::fs::write(&source, "22").unwrap();
        let first = start + POLL_INTERVAL;
        assert!(
            state.poll(first).is_none(),
            "a fresh edit waits to hold still"
        );
        let stable = first + STABLE_INTERVAL.max(POLL_INTERVAL);
        assert!(
            matches!(state.poll(stable), Some(Update::Replace(changed)) if changed == [source.clone()])
        );
        assert!(state.poll(stable + POLL_INTERVAL).is_none());
        std::fs::remove_file(&source).unwrap();
        let removed = stable + POLL_INTERVAL * 2;
        assert!(state.poll(removed).is_none());
        assert!(matches!(
            state.poll(removed + STABLE_INTERVAL.max(POLL_INTERVAL)),
            Some(Update::Restart)
        ));
    }

    #[test]
    fn package_scope_metadata_restarts() {
        let directory = scratch("package");
        let source = directory.join("main.js");
        let package = directory.join("package.json");
        std::fs::write(&source, "").unwrap();
        std::fs::write(&package, "{}").unwrap();
        let mut state = HmrState::new(source);
        let start = Instant::now();
        assert!(state.poll(start).is_none());
        std::fs::write(&package, r#"{"type":"module"}"#).unwrap();
        assert!(state.poll(start + POLL_INTERVAL).is_none());
        let stable = start + POLL_INTERVAL + STABLE_INTERVAL.max(POLL_INTERVAL);
        assert!(matches!(state.poll(stable), Some(Update::Restart)));
    }
}
