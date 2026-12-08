use super::*;

impl SharedNodeState {
    /// Forget cached guest handles before bootstrapping a replacement VM heap.
    pub(crate) fn reset_cached_vm_roots(&mut self) {
        self.reset_cached_runtime_roots();
        self.reset_cached_net_and_process_roots();
        self.reset_cached_crypto_roots();
        self.trace.reset_cached_vm_roots();
        self.scheduler.reset_cached_vm_roots();
        self.async_hooks.reset_cached_vm_roots();
    }

    fn reset_cached_runtime_roots(&mut self) {
        self.native.performance = Default::default();
        self.vm_scripts = Default::default();
        self.builtin_cache.clear();
        self.diagnostics = Default::default();
        self.buffer_pool = Default::default();
        self.messaging.reset();
        self.dns_channels.reset();
        self.serdes.reset();
        self.commonjs_cache = None;
        self.module_parent_api = None;
        self.active_esm_requires.clear();
        self.module_require_trace_active = false;
        self.event_targets_api = None;
        self.intrinsics = Default::default();
        self.node_error_api = None;
        self.process.module = None;
        self.process.capture_state = None;
        self.path_module = None;
        self.timer_handle_api = None;
        self.tick_invocation = None;
        self.collected_pruned_epoch = None;
        self.error_event_name = None;
        self.stream_high_water_marks = Default::default();
        self.emitter_keys = None;
        self.timer_duration_warnings = Default::default();
        self.sqlite = Default::default();
        self.native.zlib = Default::default();
        self.hmr = None;
        self.fs_watch = Default::default();
        #[cfg(quench_icu)]
        {
            self.icu_converters = Default::default();
        }
        self.fs_classes = Default::default();
        self.fs_stat_watch = Default::default();
    }

    fn reset_cached_net_and_process_roots(&mut self) {
        self.tcp = Default::default();
        self.dns = Default::default();
        self.stdin = Default::default();
        self.process.ipc = Default::default();
        self.node_test = Default::default();
        self.cluster = Default::default();
        self.http = Default::default();
        self.http2 = Default::default();
        self.net.sockets.clear();
        self.net.closing_sockets.clear();
        self.net.socket_close_completed = None;
        self.net.servers.clear();
        self.child_processes.clear();
        self.net.socket_constructor = None;
        self.net.handle_owner_symbol = None;
        self.net.server_on_connection = None;
        self.net.handle_onclose_symbol = None;
        self.net.socket_option_keys = None;
        self.udp = Default::default();
        self.native.async_wrap = Default::default();
        self.native.pipe = Default::default();
        self.native.stream = Default::default();
        self.native.tcp_listeners.clear();
        self.net.handle_identities.clear();
        self.net.handle_close_callbacks.clear();
    }

    fn reset_cached_crypto_roots(&mut self) {
        self.tls_contexts = Armed::default();
        self.crypto_key_material = Armed::default();
        self.crypto_secret_jobs = Armed::default();
        #[cfg(quench_openssl_provider)]
        {
            self.crypto_hashes = Armed::default();
            self.crypto = Armed::default();
            self.crypto_signatures = Armed::default();
        }
    }
}
