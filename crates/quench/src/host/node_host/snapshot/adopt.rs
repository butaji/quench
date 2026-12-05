//! Adopting the process state of a dumped host: what a snapshot leaves to the restoring process
//! (`NodeHost::write_snapshot`) comes from the host this process made.

use super::*;
use std::cell::RefCell;

/// Puts `fresh`'s value in `slot` and leaves the dumped value in `fresh`. The caller leaks `fresh`:
/// a dumped host's value, whose descriptors and mappings were the dumping process's, is numbered
/// like this process's own.
fn adopt<T>(slot: &mut T, fresh: &mut T) {
    std::mem::swap(slot, fresh);
}

impl NodeHost {
    /// Makes this host, which a dump of a run saved at rest holds (`aot::image_dump`), this
    /// process's: every field the snapshot leaves to the restoring process (`write_snapshot`)
    /// comes from `fresh`, the host this process made, so the host is the one restoring the
    /// snapshot over `fresh` (`read_snapshot`) would have made.
    pub(crate) fn adopt_process(&mut self, mut fresh: NodeHost) {
        self.adopt_installation(&mut fresh);
        self.adopt_shared_state(&fresh.shared_state);
        // What `fresh` holds now is the dumping process's, whose descriptors and mappings this
        // process numbers as its own: never dropped.
        std::mem::forget(fresh);
    }

    /// The installation, the process's own entry and environment, and the state a snapshot
    /// leaves to the restoring process.
    fn adopt_installation(&mut self, fresh: &mut NodeHost) {
        #[cfg(feature = "native-execution")]
        {
            adopt(&mut self.module_assets, &mut fresh.module_assets);
            adopt(
                &mut self.native_program_resolver,
                &mut fresh.native_program_resolver,
            );
        }
        adopt(&mut self.compile_cache, &mut fresh.compile_cache);
        adopt(&mut self.capabilities, &mut fresh.capabilities);
        adopt(&mut self.commonjs_entry, &mut fresh.commonjs_entry);
        adopt(&mut self.inline_source, &mut fresh.inline_source);
        adopt(
            &mut self.eval_builtin_globals,
            &mut fresh.eval_builtin_globals,
        );
        adopt(
            &mut self.eval_source_nonempty,
            &mut fresh.eval_source_nonempty,
        );
        adopt(&mut self.eval_print, &mut fresh.eval_print);
        adopt(&mut self.eval_crypto, &mut fresh.eval_crypto);
        adopt(&mut self.net_pending_writes, &mut fresh.net_pending_writes);
        adopt(&mut self.net_pending_ends, &mut fresh.net_pending_ends);
        adopt(
            &mut self.net_pending_destroys,
            &mut fresh.net_pending_destroys,
        );
        adopt(&mut self.building_snapshot, &mut fresh.building_snapshot);
        adopt(&mut self.snapshot_builtins, &mut fresh.snapshot_builtins);
        adopt(&mut self.resolved_imports, &mut fresh.resolved_imports);
        adopt(&mut self.esm_required, &mut fresh.esm_required);
    }

    /// The shared Node state: `fresh`'s runtime and process state swapped into this host's.
    fn adopt_shared_state(&self, fresh: &RefCell<SharedNodeState>) {
        let mut fresh = fresh.borrow_mut();
        let mut dumped = self.shared_state.borrow_mut();
        swap_runtime_state(&mut dumped, &mut fresh);
        swap_process_and_sockets(&mut dumped, &mut fresh);
    }
}

/// Swaps the runtime's task, scheduling, file and process state of `fresh` into `dumped`.
fn swap_runtime_state(dumped: &mut SharedNodeState, fresh: &mut SharedNodeState) {
    std::mem::swap(&mut dumped.native_tasks, &mut fresh.native_tasks);
    std::mem::swap(&mut dumped.scheduler, &mut fresh.scheduler);
    std::mem::swap(&mut dumped.fs, &mut fresh.fs);
    std::mem::swap(&mut dumped.sqlite, &mut fresh.sqlite);
    std::mem::swap(&mut dumped.cwd, &mut fresh.cwd);
    std::mem::swap(
        &mut dumped.active_esm_requires,
        &mut fresh.active_esm_requires,
    );
    std::mem::swap(&mut dumped.process_argv, &mut fresh.process_argv);
    std::mem::swap(&mut dumped.process_control, &mut fresh.process_control);
    std::mem::swap(&mut dumped.process_signals, &mut fresh.process_signals);
    std::mem::swap(&mut dumped.node_test, &mut fresh.node_test);
    std::mem::swap(&mut dumped.cluster, &mut fresh.cluster);
    std::mem::swap(&mut dumped.hmr, &mut fresh.hmr);
    std::mem::swap(&mut dumped.repl_resources, &mut fresh.repl_resources);
}

/// Swaps the output and options of `fresh` into `dumped`, then its socket state.
fn swap_process_and_sockets(dumped: &mut SharedNodeState, fresh: &mut SharedNodeState) {
    std::mem::swap(
        &mut dumped.unhandled_rejection_mode,
        &mut fresh.unhandled_rejection_mode,
    );
    std::mem::swap(&mut dumped.output, &mut fresh.output);
    std::mem::swap(&mut dumped.stdout_output, &mut fresh.stdout_output);
    std::mem::swap(
        &mut dumped.module_require_trace_active,
        &mut fresh.module_require_trace_active,
    );
    std::mem::swap(&mut dumped.exec_argv, &mut fresh.exec_argv);
    std::mem::swap(&mut dumped.cli_options, &mut fresh.cli_options);
    std::mem::swap(&mut dumped.report_config, &mut fresh.report_config);
    std::mem::swap(
        &mut dumped.initial_node_options,
        &mut fresh.initial_node_options,
    );
    std::mem::swap(
        &mut dumped.initial_pending_deprecation,
        &mut fresh.initial_pending_deprecation,
    );
    swap_socket_state(dumped, fresh);
}

/// Swaps the sockets, servers, child processes and poll sources of `fresh` into `dumped`.
fn swap_socket_state(dumped: &mut SharedNodeState, fresh: &mut SharedNodeState) {
    std::mem::swap(&mut dumped.net_sockets, &mut fresh.net_sockets);
    std::mem::swap(
        &mut dumped.net_closing_sockets,
        &mut fresh.net_closing_sockets,
    );
    std::mem::swap(
        &mut dumped.native_tcp_listeners,
        &mut fresh.native_tcp_listeners,
    );
    std::mem::swap(&mut dumped.net_servers, &mut fresh.net_servers);
    std::mem::swap(&mut dumped.child_processes, &mut fresh.child_processes);
    std::mem::swap(
        &mut dumped.net_handle_identities,
        &mut fresh.net_handle_identities,
    );
    std::mem::swap(
        &mut dumped.net_handle_close_callbacks,
        &mut fresh.net_handle_close_callbacks,
    );
    std::mem::swap(&mut dumped.poll_sources, &mut fresh.poll_sources);
}
