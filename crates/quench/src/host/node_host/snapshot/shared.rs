//! The shared Node state's part of a startup snapshot, written and read in one order: the
//! runtime's modules, then the module roots, the process's intrinsics, and the network handles.

use super::*;
use crate::host::startup_snapshot::{HostSnap, require_quiescent};
use quench_runtime::{SnapshotReader, SnapshotWriter};

impl SharedNodeState {
    pub(super) fn write_snapshot(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.require_quiescent_runtime()?;
        self.require_no_sockets()?;
        self.write_runtime_modules(writer)?;
        self.write_module_roots(writer)?;
        self.write_process_intrinsics(writer)?;
        self.write_net_handles(writer)
    }

    /// Requires the native tasks, scheduled callbacks, files, signals, sqlite handles and ESM
    /// requires of a snapshot to be quiescent.
    fn require_quiescent_runtime(&self) -> Result<(), String> {
        require_quiescent(
            self.native_tasks.snapshot_quiescent(),
            "the native task pool",
        )?;
        require_quiescent(self.scheduler.snapshot_quiescent(), "scheduled callbacks")?;
        require_quiescent(self.fs.snapshot_quiescent(), "open file descriptors")?;
        require_quiescent(
            self.process_signals.snapshot_quiescent(),
            "signal listeners",
        )?;
        require_quiescent(
            self.sqlite
                .get::<crate::modules::sqlite_shared_vm::State>()
                .is_none_or(crate::modules::sqlite_shared_vm::State::snapshot_quiescent),
            "open sqlite handles",
        )?;
        require_quiescent(self.active_esm_requires.is_empty(), "an ESM require")?;
        Ok(())
    }

    /// Requires no socket, server, listener or child process to be open at a snapshot.
    fn require_no_sockets(&self) -> Result<(), String> {
        require_quiescent(
            self.net_sockets.is_empty()
                && self.net_closing_sockets.is_empty()
                && self.native_tcp_listeners.is_empty()
                && self.net_servers.is_empty()
                && self.child_processes.is_empty()
                && self.net_handle_identities.is_empty()
                && self.net_handle_close_callbacks.is_empty(),
            "a socket, server or child process",
        )?;
        Ok(())
    }

    /// The first section: the crypto and ICU providers, and the runtime's own modules.
    fn write_runtime_modules(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        #[cfg(quench_icu)]
        self.icu_converters.write_snapshot(writer)?;
        #[cfg(quench_openssl_provider)]
        {
            self.crypto_hashes.write_snapshot(writer)?;
            self.crypto.write_snapshot(writer)?;
            self.crypto_signatures.write_snapshot(writer)?;
        }
        self.dns_channels.write_snapshot(writer)?;
        self.vm_scripts.write_snapshot(writer)?;
        self.async_hooks.write_snapshot(writer)?;
        self.dns.write_snapshot(writer)?;
        self.performance_native.write_snapshot(writer)?;
        self.fs_watch.write_snapshot(writer)?;
        self.tls_contexts.write_snapshot(writer)?;
        self.fs_classes.write_snapshot(writer)?;
        self.fs_stat_watch.write_snapshot(writer)?;
        Ok(())
    }

    /// The second section: the module roots, buffers, and the bootstrap's intrinsics.
    fn write_module_roots(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.module_parent_api.write(writer)?;
        self.builtin_cache.write(writer)?;
        self.buffer_pool.write_snapshot(writer)?;
        self.commonjs_cache.write(writer)?;
        self.event_targets_api.write(writer)?;
        self.trace.write_snapshot(writer)?;
        self.util_intrinsics.write(writer)?;
        self.node_error_api.write(writer)?;
        self.stdin.write_snapshot(writer)?;
        self.process_ipc.write_snapshot(writer)?;
        self.crypto_key_material.write_snapshot(writer)?;
        self.crypto_secret_jobs.write_snapshot(writer)?;
        self.zlib_native.write_snapshot(writer)?;
        self.messaging.write_snapshot(writer)?;
        self.serdes.write_snapshot(writer)?;
        Ok(())
    }

    /// The third section: the process's intrinsics and timers.
    fn write_process_intrinsics(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.net_auto_select_family_attempt_timeout.write(writer)?;
        self.net_auto_select_family.write(writer)?;
        self.process_module.write(writer)?;
        self.process_capture_state.write(writer)?;
        self.path_module.write(writer)?;
        self.timer_handle_api.write(writer)?;
        self.emitter_keys.write(writer)?;
        self.tick_invocation.write(writer)?;
        self.stream_intrinsics.write(writer)?;
        self.stream_high_water_marks.write(writer)?;
        self.timer_duration_warnings.write(writer)?;
        self.diagnostics.write(writer)?;
        Ok(())
    }

    /// The last section: the network handles, and the roots every handle's symbols name.
    fn write_net_handles(&self, writer: &mut SnapshotWriter<'_>) -> Result<(), String> {
        self.http.write_snapshot(writer)?;
        self.http2.write_snapshot(writer)?;
        self.tcp.write_snapshot(writer)?;
        self.net_socket_close_completed.write(writer)?;
        self.udp.write_snapshot(writer)?;
        self.native_async_wrap.write_snapshot(writer)?;
        self.native_pipe.write_snapshot(writer)?;
        self.native_stream.write_snapshot(writer)?;
        self.child_process_shell_args_warning_emitted
            .write(writer)?;
        for root in [
            &self.net_socket_constructor,
            &self.net_handle_owner_symbol,
            &self.net_server_on_connection,
            &self.net_handle_onclose_symbol,
            &self.net_socket_option_keys,
            &self.error_event_name,
        ] {
            root.write(writer)?;
        }
        Ok(())
    }

    /// Restores what `write_snapshot` wrote over this process's fresh state.
    pub(super) fn read_snapshot(
        &mut self,
        reader: &mut SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        self.read_runtime_modules(reader)?;
        self.read_module_roots(reader)?;
        self.read_process_intrinsics(reader)?;
        self.read_net_handles(reader)
    }

    fn read_runtime_modules(&mut self, reader: &mut SnapshotReader<'_, '_>) -> Result<(), String> {
        #[cfg(quench_icu)]
        self.icu_converters.read_snapshot(reader)?;
        #[cfg(quench_openssl_provider)]
        {
            self.crypto_hashes.unarmed().read_snapshot(reader)?;
            self.crypto.unarmed().read_snapshot(reader)?;
            self.crypto_signatures.unarmed().read_snapshot(reader)?;
        }
        self.dns_channels.read_snapshot(reader)?;
        self.vm_scripts.read_snapshot(reader)?;
        self.async_hooks.read_snapshot(reader)?;
        self.dns.read_snapshot(reader)?;
        self.performance_native.read_snapshot(reader)?;
        self.fs_watch.read_snapshot(reader)?;
        self.tls_contexts.unarmed().read_snapshot(reader)?;
        self.fs_classes.read_snapshot(reader)?;
        self.fs_stat_watch.read_snapshot(reader)?;
        Ok(())
    }

    fn read_module_roots(&mut self, reader: &mut SnapshotReader<'_, '_>) -> Result<(), String> {
        self.module_parent_api = HostSnap::read(reader)?;
        self.builtin_cache = HostSnap::read(reader)?;
        self.buffer_pool.read_snapshot(reader)?;
        self.commonjs_cache = HostSnap::read(reader)?;
        self.event_targets_api = HostSnap::read(reader)?;
        self.trace.read_snapshot(reader)?;
        self.util_intrinsics = HostSnap::read(reader)?;
        self.node_error_api = HostSnap::read(reader)?;
        self.stdin.read_snapshot(reader)?;
        self.process_ipc.read_snapshot(reader)?;
        self.crypto_key_material.unarmed().read_snapshot(reader)?;
        self.crypto_secret_jobs.unarmed().read_snapshot(reader)?;
        self.zlib_native.read_snapshot(reader)?;
        self.messaging.read_snapshot(reader)?;
        self.serdes.read_snapshot(reader)?;
        Ok(())
    }

    fn read_process_intrinsics(
        &mut self,
        reader: &mut SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        self.net_auto_select_family_attempt_timeout = HostSnap::read(reader)?;
        self.net_auto_select_family = HostSnap::read(reader)?;
        self.process_module = HostSnap::read(reader)?;
        self.process_capture_state = HostSnap::read(reader)?;
        self.path_module = HostSnap::read(reader)?;
        self.timer_handle_api = HostSnap::read(reader)?;
        self.emitter_keys = HostSnap::read(reader)?;
        self.tick_invocation = HostSnap::read(reader)?;
        self.stream_intrinsics = HostSnap::read(reader)?;
        self.stream_high_water_marks = HostSnap::read(reader)?;
        self.timer_duration_warnings = HostSnap::read(reader)?;
        self.diagnostics = HostSnap::read(reader)?;
        Ok(())
    }

    fn read_net_handles(&mut self, reader: &mut SnapshotReader<'_, '_>) -> Result<(), String> {
        self.http.read_snapshot(reader)?;
        self.http2.read_snapshot(reader)?;
        self.tcp.read_snapshot(reader)?;
        self.net_socket_close_completed = HostSnap::read(reader)?;
        self.udp.read_snapshot(reader)?;
        self.native_async_wrap.read_snapshot(reader)?;
        self.native_pipe.read_snapshot(reader)?;
        self.native_stream.read_snapshot(reader)?;
        self.child_process_shell_args_warning_emitted = HostSnap::read(reader)?;
        for root in [
            &mut self.net_socket_constructor,
            &mut self.net_handle_owner_symbol,
            &mut self.net_server_on_connection,
            &mut self.net_handle_onclose_symbol,
            &mut self.net_socket_option_keys,
            &mut self.error_event_name,
        ] {
            *root = HostSnap::read(reader)?;
        }
        Ok(())
    }
}
