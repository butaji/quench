//! The host operations of the process, child processes, cluster, workers, the OS and the terminal, by module.

/// Appends this part's families to the catalog and passes it to the next part.
macro_rules! process {
    ($next:ident $(, $rest:ident)*; $($done:tt)*) => { $next! { $($rest),*; $($done)*
    family crate::modules::process_shared_vm {
        method "processStdoutGet" (0) => stdout_get,
        method "processStderrGet" (0) => stderr_get,
        method "processRawUmask" (0) => raw_umask,
        method "gc" (0) => collect_garbage,
        method "uptime" (0) => uptime,
        method "processExitCodeGet" (0) => exit_code_get,
        method "processExitCodeSet" (1) => exit_code_set,
        method "processExit" (1) => exit,
        method "processEmitExitEvent" (1) => emit_exit_event,
        method "reallyExit" (1) => really_exit,
        method "processStreamWrite" (1) => stream_write,
        method "processStdioEnd" (3) => stdio_end,
        method "processStdioEndCallback" (0) => stdio_end_callback,
        method "processStdioReference" (0) => stdio_reference,
        method "processGlobalGet" (0) => global_get,
        method "processGlobalSet" (1) => global_set,
        method "processCwd" (0) => cwd,
        method "processGetgroups" (0) => getgroups,
        method "processGetuid" (0) => getuid,
        method "processGeteuid" (0) => geteuid,
        method "processGetgid" (0) => getgid,
        method "processGetegid" (0) => getegid,
        method "processSetuid" (1) => setuid,
        method "processSeteuid" (1) => seteuid,
        method "processSetgid" (1) => setgid,
        method "processSetegid" (1) => setegid,
        method "processSetgroups" (1) => setgroups,
        method "processInitgroups" (2) => initgroups,
        method "processHrtime" (1) => hrtime,
        method "processHrtimeBigint" (0) => hrtime_bigint,
        method "processChdir" (1) => chdir,
        method "processUmask" (1) => umask,
        method "processKillNative" (2) => kill_native,
        method "processKill" (2) => kill,
        method "processRawDebug" (0) => raw_debug,
        method "processLoadEnvFile" (1) => load_env_file,
        method "processEnvSet" (4) => env_set,
        method "processEnvDefineProperty" (3) => env_define_property,
        method "processEnvDeleteProperty" (2) => env_delete_property,
        method "processSetUncaughtExceptionCaptureCallback" (1) => set_uncaught_exception_capture_callback,
        method "processHasUncaughtExceptionCaptureCallback" (0) => has_uncaught_exception_capture_callback,
        method "processAddUncaughtExceptionCaptureCallback" (1) => add_uncaught_exception_capture_callback,
        method "processGetActiveHandles" (0) => get_active_handles,
        method "nextTick" (1, beside) => next_tick,
        method "processStartListeningSignal" (1) => start_listening_signal,
        method "processStopListeningSignal" (1) => stop_listening_signal,
        method "processWarningListenerInitialize" (0) => initialize_warning_listener,
        method "processEmitWarningInitialize" (0) => initialize_emit_warning,
        method "processEnvInitialize" (0) => initialize_env,
        method "processInfoInitialize" (0) => initialize_info,
    }
    family crate::modules::primordials_shared_vm {
        method "primordialsCopy" (7, beside) => copy,
    }
    family crate::modules::cluster {
        method "clusterWorker" (1) => worker_construct,
        method "clusterWorkerForwardError" (2) => worker_forward_error,
        method "clusterWorkerForwardMessage" (2) => worker_forward_message,
        method "clusterWorkerKill" (0) => worker_kill,
        method "clusterWorkerSend" (0) => worker_send,
        method "clusterWorkerIsDead" (0) => worker_is_dead,
        method "clusterWorkerIsConnected" (0) => worker_is_connected,
        method "clusterSetupPrimary" (1) => primary::setup_primary,
        method "clusterFork" (1) => primary::fork,
        method "clusterDisconnect" (1) => primary::disconnect,
        method "clusterDisconnectedAll" (0) => primary::disconnected_all_tick,
        method "clusterPrimaryWorkerMessage" (2) => primary::worker_message,
        method "clusterPrimaryWorkerExit" (2) => primary::worker_exit,
        method "clusterPrimaryWorkerDisconnected" (0) => primary::worker_disconnected,
        method "clusterPrimaryInternalMessage" (2) => primary::internal_message,
        method "clusterPrimaryWorkerDisconnect" (0) => primary::worker_disconnect,
        method "clusterPrimaryWorkerDestroy" (1) => primary::worker_destroy,
        method "clusterRoundRobinConnection" (1) => primary::round_robin_connection,
        method "clusterRoundRobinListening" (0) => primary::round_robin_listening,
        method "clusterRoundRobinError" (1) => primary::round_robin_error,
        method "clusterSetupWorker" (0) => child::setup_worker,
        method "clusterChildDisconnected" (0) => child::disconnected,
        method "clusterChildExit" (0) => child::exit_now,
        method "clusterChildInternalMessage" (2) => child::internal_message,
        method "clusterChildServerListening" (0) => child::server_listening,
        method "clusterChildServerClosed" (0) => child::server_closed_count,
        method "clusterFakeHandleNoop" (0) => child::fake_handle_noop,
        method "clusterChildWorkerDisconnect" (0) => child::worker_disconnect,
        method "clusterChildWorkerDestroy" (0) => child::worker_destroy,
    }
    family crate::modules::process_memory_shared_vm {
        method "availableMemory" (0) => available,
        method "constrainedMemory" (0) => constrained,
    }
    family crate::modules::process_metrics_shared_vm {
        #[cfg(unix)]
        method "processMetricsHrtime" (0) => hrtime,
        #[cfg(unix)]
        method "processMetricsHrtimeBigInt" (0) => hrtime_bigint,
        #[cfg(unix)]
        method "processMetricsCpu" (0) => process_cpu,
        #[cfg(unix)]
        method "processMetricsThreadCpu" (0) => thread_cpu,
        #[cfg(unix)]
        method "processMetricsResources" (0) => resources,
        #[cfg(unix)]
        method "processMetricsRss" (0) => rss,
        method "processMetricsMemoryUsage" (1) => memory_usage,
        method "processMetricsPatchProcessObject" (1) => patch_process_object,
        #[cfg(unix)]
        method "processCpuUsage" (1) => public_process_cpu,
        #[cfg(unix)]
        method "processThreadCpuUsage" (1) => public_thread_cpu,
        #[cfg(unix)]
        method "processMemoryUsage" (0) => public_memory_usage,
        #[cfg(unix)]
        method "processResourceUsage" (0) => public_resource_usage,
        #[cfg(unix)]
        method "processExecvePublic" (1) => public_execve,
    }
    family crate::modules::process_execve_shared_vm {
        #[cfg(unix)]
        method "processExecve" (3) => execve,
    }
    family crate::modules::process_fatal_exception_route {
        method "processDefaultFatalException" (2) => default_handler,
        method "processDispatchFatalException" (2) => dispatch,
    }
    family crate::modules::process_surface {
        method "processConstructor" (0) => constructor,
        method "processProtoAccess" (0) => proto_access,
        method "processLoadEnvFileNone" (0) => load_env_file_none,
        method "processKillPortable" (2) => kill_portable,
    }
    family crate::modules::process_stdin_shared_vm {
        method "processOpenStdin" (0) => open,
        method "processStdin" (0) => get,
        method "processStdinRead" (1) => read,
        method "processStdinPause" (0) => pause,
        method "processStdinRef" (0) => reference,
        method "processStdinPump" (0) => pump,
        method "processStdinDestroy" (2) => destroy,
    }
    family crate::modules::messaging_binding_shared_vm {
        method "messagingSetDeserializer" (1) => set_deserializer,
    }
    family crate::host::shared_vm::bootstrap_globals {
        method "processEventsInitialize" (0) => initialize_process_events,
    }
    family crate::modules::process_lazy_shared_vm {
        method "processSurfaceInitialize" (0) => initialize,
        method "processGetActiveResourcesInfo" (0) => active_resources_info,
        method "processGetActiveRequests" (0) => active_requests,
        method "processSetSourceMapsEnabled" (1) => set_source_maps_enabled,
        method "processSourceMapsEnabled" (0) => source_maps_enabled,
        method "processAbort" (0) => abort,
        method "processGetBuiltinModule" (1) => get_builtin_module,
        method "processRef" (1) => ref_object,
        method "processUnref" (1) => unref_object,
        method "processAllowedFlagsGet" (0) => allowed_flags_get,
        method "processAllowedFlagsSet" (1) => allowed_flags_set,
        method "processFlagsAdd" (0) => flags_add,
        method "processFlagsDelete" (0) => flags_delete,
        method "processFlagsClear" (0) => flags_clear,
        method "processFlagsHas" (1) => flags_has,
        method "processFlagsEntries" (0) => flags_entries,
        method "processFlagsForEach" (1) => flags_for_each,
        method "processFlagsValues" (0) => flags_values,
        method "processFlagsSize" (0) => flags_size,
        method "processFinalizationGet" (0) => finalization_get,
        method "processFinalizationSet" (1) => finalization_set,
        method "processFinalizationRegister" (2) => finalization_register,
        method "processFinalizationRegisterBeforeExit" (2) => finalization_register_before_exit,
        method "processFinalizationUnregister" (1) => finalization_unregister,
        method "processFinalizationRun" (0) => finalization_run,
    }
    family crate::modules::report_configuration_shared_vm {
        method "processReport" (0) => report,
        method "reportConfigGet" (0) => get,
        method "reportConfigSet" (0) => set,
        method "reportBindingGet" (1) => binding_get_report,
        method "reportBindingWrite" (4) => binding_write_report,
        method "reportGet" (1) => get_report,
        method "reportWrite" (2) => write_report,
        method "reportPropertySet" (1) => set_property,
        method "reportSignal" (1) => signal_report,
    }
    family crate::modules::process_binding_shared_vm {
        method "processBinding" (1) => binding,
    }
    family crate::modules::child_process_ipc_shared_vm {
        method "processIpcListenerReference" (1) => listener_reference,
        #[cfg(unix)]
        method "childProcessForkChild" (2) => fork_child,
        method "ipcSend" (4) => send,
        method "ipcDisconnect" (0) => disconnect,
        method "ipcDescriptor" (0) => descriptor,
        method "ipcReference" (0) => reference,
        method "ipcReferenceCounted" (0) => reference_counted,
        method "ipcComplete" (2) => complete,
        method "ipcCloseHandle" (1) => close_transferred_handle,
        method "ipcDecode" (4) => decode,
        method "ipcEmit" (3) => emit,
    }
    family crate::host::hmr {
        method "hmrApply" (1) => apply_operation,
        method "hmrHotAccept" (2) => hot_accept,
        method "hmrHotDispose" (1) => hot_dispose,
        method "hmrHotDecline" (0) => hot_decline,
        method "hmrHotInvalidate" (0) => hot_invalidate,
    }
    family crate::modules::ipc_serdes_shared_vm {
        method "ipcSerdesSerialize" (2) => serialize_native,
        method "ipcSerdesDeserialize" (1) => deserialize_native,
    }
    family crate::modules::child_process_options_shared_vm {
        method "childProcessSyncOptions" (2) => sync_options,
        method "childProcessValidateFile" (1) => validate_file,
        method "childProcessPrepareOptions" (2) => prepare,
    }
    family crate::modules::child_process_shared_vm {
        method "childProcessReference" (2, beside) => reference_child,
        method "childProcessHandleReference" (0) => reference_handle,
        method "childProcessHandleHasRef" (0) => handle_has_ref,
        method "childProcessDispose" (1) => dispose_child,
        method "childProcessSpawnSync" (3) => spawn_sync,
        method "childProcessShellArgsWarning" (1) => shell_args_warning,
        method "childProcessConstruct" (3) => construct_child,
        method "childProcessPrototypeSpawn" (1) => prototype_spawn,
        method "childProcessSpawnFailed" (3) => spawn_failed,
        method "childProcessSpawnFailedRun" (0) => spawn_failed_run,
        method "childProcessSpawnFailedFlush" (0) => spawn_failed_flush,
        method "childProcessSpawnFailedClosed" (0) => spawn_failed_closed,
        method "childProcessSpawnSucceeded" (1) => spawn_succeeded,
        method "childProcessSpawnSucceededRun" (0) => spawn_succeeded_run,
        method "childProcessFlushStdio" (1) => queue_stdio_flush,
        method "childProcessFlushStdioRun" (1) => flush_stdio,
        method "childProcessRead" (2) => request_read,
        method "childProcessReadExtra" (2) => request_extra_read,
        method "childProcessRegister" (5) => register_child,
        method "childProcessStreamClosed" (0) => stream_closed,
        method "childProcessWrite" (3) => write_child,
        method "childProcessWriteExtra" (4) => write_extra_child,
        method "childProcessEnd" (2) => end_child,
        method "childProcessEndExtra" (3) => end_extra_child,
        method "childProcessDestroyInput" (3) => destroy_input,
        method "childProcessPrepareExit" (3) => prepare_exit,
    }
    family crate::modules::child_process_exec_shared_vm {
        method "execFile" (4) => exec_file,
        method "exec" (3) => exec,
        method "childProcessPromiseExec" (1) => promise_exec,
        method "childProcessPromiseExecSettled" (3) => promise_settled,
        method "execFileEvent" (2) => event,
    }
    family crate::modules::process_warning_shared_vm {
        method "processEmitWarning" (4) => emit,
        method "processEmitWarningEvent" (0) => emit_event,
        method "processOnWarning" (1) => on,
    }
    family crate::modules::shared_event_loop {
        method "asyncTickInvoke" (0) => invoke_tick,
        method "nativeOptionalCallbackSlot" (1) => optional_callback,
    }
    family crate::modules::child_process_fork_shared_vm {
        method "childProcessForkPlan" (3) => plan,
    }
    family crate::modules::child_process_input_shared_vm {
        method "childProcessInputComplete" (2) => complete,
    }
    family crate::modules::child_process_class_shared_vm {
        method "childProcessClassConstruct" (0) => construct,
        method "childProcessKill" (0) => kill,
        method "childProcessRef" (0) => reference_method,
        method "childProcessUnref" (0) => unreference_method,
        method "childProcessDisposeMethod" (0) => dispose_method,
        method "childProcessDispatch" (3) => dispatch,
        method "childProcessOutputRead" (0) => output_read,
        method "childProcessDestroyReceiver" (0) => destroy_receiver,
        method "childProcessInputWrite" (3) => input_write,
        method "childProcessInputFinal" (1) => input_final,
        method "childProcessInputDestroy" (2) => input_destroy,
        method "childProcessExtraRead" (0) => extra_read,
        method "childProcessExtraWrite" (3) => extra_write,
        method "childProcessExtraFinal" (1) => extra_final,
        method "childProcessInitialize" (4) => initialize,
        method "childProcessAbort" (0) => abort,
        method "childProcessReportError" (0) => report_error,
        method "childProcessTimeout" (0) => timeout,
        method "childProcessSpawnPublic" (3) => spawn,
        method "childProcessSpawnSyncPublic" (3) => spawn_sync,
        method "childProcessExecSync" (2) => exec_sync,
        method "childProcessExecFileSync" (3) => exec_file_sync,
        method "childProcessFork" (3) => fork,
    }
    family crate::modules::os_binding_shared_vm {
        #[cfg(unix)]
        method "osAvailableParallelism" (0) => available_parallelism,
        #[cfg(unix)]
        method "osBindingCpus" (0) => cpus,
        #[cfg(unix)]
        method "osBindingHome" (0) => home,
        #[cfg(unix)]
        method "osBindingHostname" (0) => hostname,
        #[cfg(unix)]
        method "osBindingInterfaces" (0) => interfaces,
        #[cfg(unix)]
        method "osBindingLoadavg" (0) => loadavg,
        #[cfg(unix)]
        method "osBindingGetPriority" (0) => get_priority,
        #[cfg(unix)]
        method "osBindingInformation" (0) => information,
        #[cfg(unix)]
        method "osBindingUserInfo" (0) => user_info,
        #[cfg(unix)]
        method "osBindingSetPriority" (0) => set_priority,
        #[cfg(unix)]
        method "osBindingTempdir" (0) => tempdir,
        #[cfg(unix)]
        method "osBindingUptime" (0) => uptime,
    }
    family crate::modules::os_shared_vm {
        method "osString" (0) => string_operation,
        method "osFreemem" (0) => freemem_operation,
        method "osTotalmem" (0) => totalmem_operation,
        method "osUptime" (0) => uptime_operation,
        method "osNetworkInterfaces" (0) => network_interfaces_operation,
        method "osFact" (0) => fact,
        method "osGetPriority" (1) => get_priority,
        method "osSetPriority" (2) => set_priority,
        method "osUserInfo" (1) => user_info,
    }
    family crate::modules::tty_shared_vm {
        method "ttyReadStream" (2) => read_stream,
        method "ttyWriteStream" (1) => write_stream,
        method "ttySetRawMode" (1) => set_raw_mode,
        method "ttyRead" (1) => read,
        method "ttyReadRetry" (0) => read_retry,
        method "ttyWrite" (3) => write,
        method "ttyGetColorDepth" (0) => get_color_depth,
        method "ttyHasColors" (2) => has_colors,
        method "ttyRefreshSize" (0) => refresh_size,
        method "ttyGetWindowSize" (0) => get_window_size,
        method "ttyCursorHelper" (3) => cursor_helper,
        method "ttyIsatty" (1) => isatty,
    }
    family crate::modules::napi {
        method "processDlopen" (0) => dlopen,
        method "napiCallback" (0) => invoke,
        method "napiDrain" (0) => drain,
        method "napiPromiseExecutor" (2) => promise_executor,
    }
    family crate::modules::worker_shared_vm {
        method "messagingGlobalsInitialize" (0) => initialize_globals,
        method "messagingDrain" (0) => drain,
        method "workerCaptureError" (0) => capture_error,
        method "messagingPortConstructor" (0) => port_constructor,
        method "messagingPortPostMessage" (1) => port_post_message,
        method "messagingPortStart" (0) => port_start,
        method "messagingPortClose" (0) => port_close,
        method "messagingPortRef" (0) => port_ref,
        method "messagingPortUnref" (0) => port_unref,
        method "messagingPortHasRef" (0) => port_has_ref,
        method "messagingPortListenerHook" (2) => port_listener_hook,
        method "messagingHandlerGet" (0) => handler_get,
        method "messagingHandlerSet" (1) => handler_set,
        method "messagingChannelConstructor" (0) => channel_constructor,
        method "messagingMessageEventConstructor" (1) => message_event_constructor,
        method "messagingMessageEventField" (0) => message_event_field,
        method "messagingReceiveMessageOnPort" (1) => receive_message_on_port,
        method "messagingBroadcastConstructor" (1) => broadcast_constructor,
        method "messagingBroadcastName" (0) => broadcast_name,
        method "messagingBroadcastInspect" (2) => broadcast_inspect,
        method "messagingBroadcastClose" (0) => broadcast_close,
        method "messagingBroadcastPostMessage" (1) => broadcast_post_message,
        method "messagingBroadcastRef" (0) => broadcast_ref,
        method "messagingBroadcastUnref" (0) => broadcast_unref,
        method "workerConstructor" (1) => worker_constructor,
        method "workerPostMessage" (1) => worker_post_message,
        method "workerThreadTerminate" (1) => worker_terminate,
        method "workerThreadRef" (0) => worker_ref,
        method "workerThreadUnref" (0) => worker_unref,
        method "workerGetter" (0) => worker_getter,
        method "workerNotRunning" (0) => worker_not_running,
        method "workerResourceHasRef" (0) => worker_resource_has_ref,
        method "workerForward" (1) => worker_forward,
        method "workerResolveExit" (1) => worker_resolve_exit,
        method "workerTerminateCallback" (1) => worker_terminate_callback,
        method "workerEnvironmentSet" (2) => set_environment_data,
        method "workerEnvironmentGet" (1) => get_environment_data,
        method "workerMoveMessagePortToContext" (0) => move_message_port_to_context,
        method "workerPostMessageToThread" (0) => post_message_to_thread,
    }
    family crate::modules::cli_options_shared_vm {
        method "cliOptionsInfo" (0) => info,
        method "cliOptionsFlags" (0) => flags,
        method "cliOptionsValues" (0) => values,
        method "cliEmbedderOptions" (0) => embedder_options,
        method "cliParseNodeOptions" (0) => parse_environment,
        method "cliModuleInfo" (0) => internal::get_info,
        method "cliModuleValue" (1) => internal::get_value,
        method "cliModuleFlags" (0) => internal::get_flags,
        method "cliModuleAllowUnauthorized" (0) => internal::allow_unauthorized,
        method "cliModuleEmbedder" (0) => internal::get_embedder,
        method "cliModuleSchema" (0) => internal::generate_schema,
        method "cliModuleRefresh" (0) => internal::refresh,
    }
    family crate::modules::bootstrap_realm_shared_vm {
        method "realmBuiltinByUsers" (1) => can_be_required_by_users,
        method "realmBuiltinWithoutScheme" (1) => can_be_required_without_scheme,
        method "realmBuiltinNormalize" (1) => normalize_requirable_id,
        method "realmBuiltinIsBuiltin" (1) => is_builtin,
        method "realmBuiltinSchemeOnly" (0) => scheme_only_names,
        method "realmBuiltinAll" (0) => all_ids,
    }
    family crate::modules::process_permission_shared_vm {
        method "permissionHas" (2) => has,
        method "permissionDrop" (2) => drop_permission,
    }
    family crate::modules::sea_shared_vm {
        method "seaIsSea" (0) => is_sea,
        method "seaGetAsset" (2) => get_asset,
        method "seaGetRawAsset" (1) => get_raw_asset,
        method "seaGetAssetAsBlob" (2) => get_raw_asset,
        method "seaGetAssetKeys" (0) => get_asset_keys,
    }
    } };
}
pub(super) use process;
