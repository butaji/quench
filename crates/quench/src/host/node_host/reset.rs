use super::*;

impl SharedNodeState {
    /// Forget cached guest handles before bootstrapping a replacement VM heap.
    pub(crate) fn reset_cached_vm_roots(&mut self) {
        self.reset_cached_runtime_roots();
        self.reset_cached_net_and_process_roots();
        self.reset_cached_crypto_roots();
        self.modules.trace.reset_cached_vm_roots();
        self.scheduler.reset_cached_vm_roots();
        self.async_hooks.reset_cached_vm_roots();
    }

    fn reset_cached_runtime_roots(&mut self) {
        self.native.performance = Default::default();
        self.modules.vm_scripts = Default::default();
        self.apis.builtin_cache.clear();
        self.modules.diagnostics = Default::default();
        self.modules.buffer_pool = Default::default();
        self.modules.messaging.reset();
        self.modules.dns_channels.reset();
        self.modules.serdes.reset();
        self.loader.commonjs_cache = None;
        self.apis.module_parent_api = None;
        self.apis.active_esm_requires.clear();
        self.loader.module_require_trace_active = false;
        self.apis.event_targets_api = None;
        self.intrinsics = Default::default();
        self.apis.node_error_api = None;
        self.process.module = None;
        self.process.capture_state = None;
        self.apis.path_module = None;
        self.apis.timer_handle_api = None;
        self.apis.tick_invocation = None;
        self.collected_pruned_epoch = None;
        self.apis.error_event_name = None;
        self.stream_high_water_marks = Default::default();
        self.apis.emitter_keys = None;
        self.timer_duration_warnings = Default::default();
        self.timer_handles = Default::default();
        self.modules.sqlite = Default::default();
        self.native.zlib = Default::default();
        self.loader.hmr = None;
        self.modules.fs_watch = Default::default();
        #[cfg(quench_icu)]
        {
            self.modules.icu_converters = Default::default();
        }
        self.modules.fs_classes = Default::default();
        self.modules.fs_stat_watch = Default::default();
    }

    fn reset_cached_net_and_process_roots(&mut self) {
        self.tcp = Default::default();
        self.modules.dns = Default::default();
        self.modules.stdin = Default::default();
        self.process.ipc = Default::default();
        self.modules.node_test = Default::default();
        self.modules.cluster = Default::default();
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
        self.modules.udp = Default::default();
        self.native.async_wrap = Default::default();
        self.native.pipe = Default::default();
        self.native.stream = Default::default();
        self.native.tcp_listeners.clear();
        self.net.handle_identities.clear();
        self.net.handle_close_callbacks.clear();
    }

    fn reset_cached_crypto_roots(&mut self) {
        self.modules.tls_contexts = Armed::default();
        self.modules.crypto_key_material = Armed::default();
        self.modules.crypto_secret_jobs = Armed::default();
        #[cfg(quench_openssl_provider)]
        {
            self.modules.crypto_hashes = Armed::default();
            self.modules.crypto = Armed::default();
            self.modules.crypto_signatures = Armed::default();
        }
    }
}
