//! The builders that configure a host before it runs: its entry, invocation flags, output
//! sinks and Node options.

use super::*;
use crate::shared_run::EntryGoal;

impl NodeHost {
    /// Resolve linked code by the loader's exact name, source and shaping inputs.
    #[cfg(feature = "native-execution")]
    pub fn with_native_programs(
        mut self,
        resolver: impl FnMut(
                &str,
                &[&str],
            ) -> Result<
                Option<quench_runtime::NativeJsProgram>,
                quench_runtime::NativeSourceError,
            > + 'static,
    ) -> Self {
        self.native_program_resolver = Some(Box::new(resolver));
        self
    }

    /// Execute a file through the CommonJS loader during shared-VM initialization.
    pub fn with_commonjs_entry(mut self, path: std::path::PathBuf) -> Self {
        self.commonjs_entry = Some(CommonJsEntry {
            path,
            goal: EntryGoal::Node,
        });
        self
    }

    pub fn with_commonjs_entry_goal(mut self, path: std::path::PathBuf, goal: EntryGoal) -> Self {
        self.commonjs_entry = Some(CommonJsEntry { path, goal });
        self
    }

    /// Retain the Node invocation flags supplied by the fixture adapter.
    pub fn with_exec_argv(self, exec_argv: Vec<String>) -> Result<Self, String> {
        let (cwd, node_options) = {
            let shared = self.shared_state.borrow();
            (shared.cwd.path(), shared.initial_node_options.clone())
        };
        crate::modules::util_env::load_startup_env_files(node_options.as_deref(), &exec_argv, &cwd);
        let mode =
            crate::modules::process_state::UnhandledRejectionMode::from_exec_argv(&exec_argv)?;
        let net_timeout =
            crate::modules::net_config::auto_select_family_attempt_timeout_from_exec_argv(
                &exec_argv,
            );
        let net_family = crate::modules::net_config::auto_select_family_from_exec_argv(&exec_argv);
        let mut shared = self.shared_state.borrow_mut();
        let env_node_options = super::node_options();
        let effective_node_options = env_node_options
            .as_deref()
            .or(shared.initial_node_options.as_deref());
        shared.cli_options = crate::modules::cli_options::CliOptions::parse(
            effective_node_options,
            &exec_argv,
            shared.initial_pending_deprecation,
        )?;
        shared.initial_node_options = env_node_options;
        shared.report_config = crate::modules::report_configuration_shared_vm::State::from_options(
            &shared.cli_options,
        );
        shared.trace.configure(&exec_argv);
        shared.exec_argv = exec_argv;
        shared.unhandled_rejection_mode = mode;
        if let Some(enabled) = net_family {
            shared.net_auto_select_family = enabled;
        }
        if let Some(net_timeout) = net_timeout {
            shared.net_auto_select_family_attempt_timeout = net_timeout;
        }
        drop(shared);
        Ok(self)
    }

    pub fn with_output_sink(self, sink: NodeOutputSink) -> Self {
        self.shared_state.borrow_mut().output = Some(sink);
        self
    }

    pub fn with_stdout_sink(self, sink: NodeOutputSink) -> Self {
        self.shared_state.borrow_mut().stdout_output = Some(sink);
        self
    }

    pub fn with_initial_node_options(self, options: Option<String>) -> Self {
        self.shared_state.borrow_mut().initial_node_options = options;
        self
    }
}
