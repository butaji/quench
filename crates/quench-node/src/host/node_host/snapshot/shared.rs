//! The shared Node state's part of a startup snapshot, written and read in one order: the
//! runtime's modules, then the module roots, the process's intrinsics, and the network handles.

use super::*;
use crate::host::startup_snapshot::require_quiescent;

impl SharedNodeState {
    pub(super) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.require_quiescent_runtime()?;
        self.require_no_sockets()?;
        self.write_runtime_modules(writer)?;
        self.write_module_roots(writer)?;
        self.write_process_intrinsics(writer)?;
        self.write_net_handles(writer)
    }

    /// Requires the native tasks, scheduled callbacks, files, signals, sqlite handles and ESM
    /// requires of a snapshot to be quiescent.
    fn require_quiescent_runtime(&self) -> quench_runtime::snapshot::SnapshotResult<()> {
        require_quiescent(
            self.native.tasks.snapshot_quiescent(),
            "the native task pool",
        )?;
        require_quiescent(self.scheduler.snapshot_quiescent(), "scheduled callbacks")?;
        require_quiescent(self.timer_handles.is_empty(), "timer handles")?;
        require_quiescent(self.fs.snapshot_quiescent(), "open file descriptors")?;
        require_quiescent(
            self.process.signals.snapshot_quiescent(),
            "signal listeners",
        )?;
        require_quiescent(
            self.modules
                .sqlite
                .get::<crate::modules::sqlite_shared_vm::State>()
                .is_none_or(crate::modules::sqlite_shared_vm::State::snapshot_quiescent),
            "open sqlite handles",
        )?;
        require_quiescent(self.apis.active_esm_requires.is_empty(), "an ESM require")?;
        Ok(())
    }

    /// Requires no socket, server, listener or child process to be open at a snapshot.
    fn require_no_sockets(&self) -> quench_runtime::snapshot::SnapshotResult<()> {
        require_quiescent(
            self.net.sockets.is_empty()
                && self.net.closing_sockets.is_empty()
                && self.native.tcp_listeners.is_empty()
                && self.net.servers.is_empty()
                && self.child_processes.is_empty()
                && self.net.handle_identities.is_empty()
                && self.net.handle_close_callbacks.is_empty(),
            "a socket, server or child process",
        )?;
        Ok(())
    }

    /// The first section: the crypto and ICU providers, and the runtime's own modules.
    fn write_runtime_modules(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        #[cfg(quench_icu)]
        self.modules.icu_converters.write_snapshot(writer)?;
        #[cfg(quench_openssl_provider)]
        {
            self.modules.crypto_hashes.write_snapshot(writer)?;
            self.modules.crypto.write_snapshot(writer)?;
            self.modules.crypto_signatures.write_snapshot(writer)?;
        }
        self.modules.dns_channels.write_snapshot(writer)?;
        self.modules.vm_scripts.write_snapshot(writer)?;
        self.async_hooks.write_snapshot(writer)?;
        self.modules.dns.write_snapshot(writer)?;
        self.native.performance.write_snapshot(writer)?;
        self.modules.fs_watch.write_snapshot(writer)?;
        self.modules.tls_contexts.write_snapshot(writer)?;
        self.modules.fs_classes.write_snapshot(writer)?;
        self.modules.fs_stat_watch.write_snapshot(writer)?;
        Ok(())
    }

    /// The second section: the module roots, buffers, and the bootstrap's intrinsics.
    fn write_module_roots(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        self.apis.module_parent_api.snap(writer)?;
        self.apis.builtin_cache.snap(writer)?;
        self.modules.buffer_pool.write_snapshot(writer)?;
        self.loader.commonjs_cache.snap(writer)?;
        self.apis.event_targets_api.snap(writer)?;
        self.modules.trace.write_snapshot(writer)?;
        self.intrinsics.util.snap(writer)?;
        self.apis.node_error_api.snap(writer)?;
        self.modules.stdin.write_snapshot(writer)?;
        self.process.ipc.write_snapshot(writer)?;
        self.modules.crypto_key_material.write_snapshot(writer)?;
        self.modules.crypto_secret_jobs.write_snapshot(writer)?;
        self.native.zlib.write_snapshot(writer)?;
        self.modules.messaging.write_snapshot(writer)?;
        self.modules.serdes.write_snapshot(writer)?;
        Ok(())
    }

    /// The third section: the process's intrinsics and timers.
    fn write_process_intrinsics(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        self.net.auto_select_family_attempt_timeout.snap(writer)?;
        self.net.auto_select_family.snap(writer)?;
        self.process.module.snap(writer)?;
        self.process.capture_state.snap(writer)?;
        self.apis.path_module.snap(writer)?;
        self.apis.timer_handle_api.snap(writer)?;
        self.apis.emitter_keys.snap(writer)?;
        self.apis.tick_invocation.snap(writer)?;
        self.intrinsics.stream.snap(writer)?;
        self.stream_high_water_marks.snap(writer)?;
        self.timer_duration_warnings.snap(writer)?;
        self.modules.diagnostics.snap(writer)?;
        Ok(())
    }

    /// The last section: the network handles, and the roots every handle's symbols name.
    fn write_net_handles(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        self.http.write_snapshot(writer)?;
        self.http2.write_snapshot(writer)?;
        self.tcp.write_snapshot(writer)?;
        self.net.socket_close_completed.snap(writer)?;
        self.modules.udp.write_snapshot(writer)?;
        self.native.async_wrap.write_snapshot(writer)?;
        self.native.pipe.write_snapshot(writer)?;
        self.native.stream.write_snapshot(writer)?;
        self.child_process_shell_args_warning_emitted.snap(writer)?;
        for root in [
            &self.net.socket_constructor,
            &self.net.handle_owner_symbol,
            &self.net.server_on_connection,
            &self.net.handle_onclose_symbol,
            &self.net.socket_option_keys,
            &self.apis.error_event_name,
        ] {
            root.snap(writer)?;
        }
        Ok(())
    }

    /// Restores what `write_snapshot` wrote over this process's fresh state.
    pub(super) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.read_runtime_modules(reader)?;
        self.read_module_roots(reader)?;
        self.read_process_intrinsics(reader)?;
        self.read_net_handles(reader)
    }

    fn read_runtime_modules(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        #[cfg(quench_icu)]
        self.modules.icu_converters.read_snapshot(reader)?;
        #[cfg(quench_openssl_provider)]
        {
            self.modules.crypto_hashes.unarmed().read_snapshot(reader)?;
            self.modules.crypto.unarmed().read_snapshot(reader)?;
            self.modules
                .crypto_signatures
                .unarmed()
                .read_snapshot(reader)?;
        }
        self.modules.dns_channels.read_snapshot(reader)?;
        self.modules.vm_scripts.read_snapshot(reader)?;
        self.async_hooks.read_snapshot(reader)?;
        self.modules.dns.read_snapshot(reader)?;
        self.native.performance.read_snapshot(reader)?;
        self.modules.fs_watch.read_snapshot(reader)?;
        self.modules.tls_contexts.unarmed().read_snapshot(reader)?;
        self.modules.fs_classes.read_snapshot(reader)?;
        self.modules.fs_stat_watch.read_snapshot(reader)?;
        Ok(())
    }

    fn read_module_roots(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.apis.module_parent_api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.builtin_cache = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.modules.buffer_pool.read_snapshot(reader)?;
        self.loader.commonjs_cache = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.event_targets_api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.modules.trace.read_snapshot(reader)?;
        self.intrinsics.util = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.node_error_api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.modules.stdin.read_snapshot(reader)?;
        self.process.ipc.read_snapshot(reader)?;
        self.modules
            .crypto_key_material
            .unarmed()
            .read_snapshot(reader)?;
        self.modules
            .crypto_secret_jobs
            .unarmed()
            .read_snapshot(reader)?;
        self.native.zlib.read_snapshot(reader)?;
        self.modules.messaging.read_snapshot(reader)?;
        self.modules.serdes.read_snapshot(reader)?;
        Ok(())
    }

    fn read_process_intrinsics(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.net.auto_select_family_attempt_timeout =
            quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.net.auto_select_family = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.process.module = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.process.capture_state = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.path_module = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.timer_handle_api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.emitter_keys = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.apis.tick_invocation = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.intrinsics.stream = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.stream_high_water_marks = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.timer_duration_warnings = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.modules.diagnostics = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }

    fn read_net_handles(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.http.read_snapshot(reader)?;
        self.http2.read_snapshot(reader)?;
        self.tcp.read_snapshot(reader)?;
        self.net.socket_close_completed = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.modules.udp.read_snapshot(reader)?;
        self.native.async_wrap.read_snapshot(reader)?;
        self.native.pipe.read_snapshot(reader)?;
        self.native.stream.read_snapshot(reader)?;
        self.child_process_shell_args_warning_emitted =
            quench_runtime::snapshot::Snap::unsnap(reader)?;
        for root in [
            &mut self.net.socket_constructor,
            &mut self.net.handle_owner_symbol,
            &mut self.net.server_on_connection,
            &mut self.net.handle_onclose_symbol,
            &mut self.net.socket_option_keys,
            &mut self.apis.error_event_name,
        ] {
            *root = quench_runtime::snapshot::Snap::unsnap(reader)?;
        }
        Ok(())
    }
}
