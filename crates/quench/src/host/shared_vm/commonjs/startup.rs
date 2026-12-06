//! Startup of the shared VM for a process: its globals, preloads, the entry module, and the cluster worker boundary.

use super::*;

pub(in crate::host::shared_vm) fn initialize(context: &mut Context<'_>) -> Result<(), RootedError> {
    crate::modules::process_surface::initialize(context)?;
    define_process_members(context)?;
    context.scoped(crate::modules::buffer_shared_vm::install_global)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_buffer_global");
    crate::host::resident_pages::release_read_only_pages();
    context.scoped(install_shared_web_globals)?;
    context.scoped(crate::modules::util_lazy_shared_vm::install_lazy_globals)?;
    let global = context.global_root()?;
    install_bootstrap_require(context, global)?;
    route_queue_microtask(context, global)?;
    install_host_hooks(context, global)?;
    context.scoped(install_performance_global)?;
    #[cfg(quench_openssl_provider)]
    initialize_crypto_global(context)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_primordials");
    install_console_global(context, global)?;
    // Capture once, after the last intrinsic definition and before any preload or entry.
    context.seal_startup_intrinsics();
    // Node exposes these web and timer globals as enumerable own properties.
    // The host bindings and several bootstrap polyfills use non-enumerable
    // descriptors by default, so normalize their public descriptors before
    // user preloads inspect globalThis. Node 26 also provides navigator by
    // default; retain the standard getter shape even when the engine lacks it.
    // Before the snapshot point: it reads nothing of the process.
    context.scoped(install_global_descriptors)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_global_descriptors");
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_console_global");
    crate::host::resident_pages::release_read_only_pages();
    finish_or_build_snapshot(context)
}

/// The SDK console, defined lazily: it reads its primordial snapshot on the first read of
/// `console`, inside the startup intrinsics.
fn install_console_global(context: &mut Context<'_>, global: RootId) -> Result<(), RootedError> {
    // The SDK console reads its primordial snapshot. It loads on the first read of
    // `console`, inside the startup intrinsics, so it sees the original globals whatever a
    // preload or the entry script has done; most of a run that never logs never loads it.
    let initializer = context.host_function(crate::host::shared_vm::operation!(
        "consoleGlobalInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(global, &["console"], false, initializer)?;
    Ok(())
}

/// Defines the `require` the process `getBuiltinModule` bootstrap reaches builtins through, under
/// a private global key so ESM does not acquire a user-visible global `require`.
fn install_bootstrap_require(context: &mut Context<'_>, global: RootId) -> Result<(), RootedError> {
    let bootstrap_filename =
        inline_directory(context)?.join(node_host(context).inline_source.label());
    let bootstrap_require = create_require(context, &bootstrap_filename)?;
    set(context, global, BOOTSTRAP_REQUIRE, bootstrap_require)?;
    context.release_root(bootstrap_require);
    Ok(())
}

/// Defines the host hooks the bootstrap reads from the global: the builtin export values and
/// the ESM WebAssembly instantiation.
fn install_host_hooks(context: &mut Context<'_>, global: RootId) -> Result<(), RootedError> {
    let export_values =
        context.host_function(crate::host::shared_vm::operation!("builtinExportValues"))?;
    let key = context.string_rooted(BUILTIN_EXPORT_VALUES);
    context.define_data_property_rooted(global, key, export_values, false, false, false)?;
    let instantiate_wasm =
        context.host_function(crate::host::shared_vm::operation!("esmWasmInstantiate"))?;
    let key = context.string_rooted(super::super::esm_wasm::INSTANTIATE);
    context.define_data_property_rooted(global, key, instantiate_wasm, false, false, false)?;
    Ok(())
}

/// `globalThis.crypto` installs through the crypto family's operation: an image whose program
/// never names crypto links `unlinked_operation` in its place, and no OpenSSL.
#[cfg(quench_openssl_provider)]
fn initialize_crypto_global(context: &mut Context<'_>) -> Result<(), RootedError> {
    let initialize = crate::host::shared_vm::operation!("cryptoGlobalInitialize");
    let _ = crate::host::shared_vm::call_linked(context, initialize, &[])?;
    Ok(())
}

/// The startup snapshot build preloads its builtins and stops; otherwise startup finishes with
/// the process's options, preloads and entry.
fn finish_or_build_snapshot(context: &mut Context<'_>) -> Result<(), RootedError> {
    if let Some(kind) = node_host(context).building_snapshot {
        crate::host::startup_snapshot::preload(context, kind)?;
        let builtins = std::mem::take(&mut node_host(context).snapshot_builtins);
        let names: Vec<&str> = builtins.iter().map(String::as_str).collect();
        let loaded = crate::host::startup_snapshot::preload_named(context, &names);
        node_host(context).snapshot_builtins = builtins;
        return loaded;
    }
    finish_initialize(context)
}
/// The module record, globals and printing of an inline entry (`-e`, `-p`), as Node's
/// `evalScript` binds them (a source route: `HostSourceRoutes::inline_entry`).
pub(crate) fn install_inline_entry(context: &mut Context<'_>) -> Result<(), RootedError> {
    let filename = inline_directory(context)?.join(node_host(context).inline_source.label());
    let module = module_record(context, &filename, None, false)?;
    let label = node_host(context).inline_source.label();
    let label = context.string_rooted(label);
    set(context, module, "id", label)?;
    let global = context.global_root()?;
    for name in ["exports", "require"] {
        let value = get(context, module, name)?;
        set(context, global, name, value)?;
    }
    set(context, global, "module", module)?;
    set(context, global, "__filename", label)?;
    let dirname = context.string_rooted(".");
    set(context, global, "__dirname", dirname)?;
    #[cfg(quench_openssl_provider)]
    if node_host(context).eval_crypto {
        crate::modules::eval_globals_shared_vm::bind_crypto(context)?;
    }
    if let Some(source) = node_host(context).eval_print.take() {
        let name = node_host(context).inline_source.compilation_name();
        crate::modules::eval_globals_shared_vm::print(context, &source, name)?;
    }
    Ok(())
}
/// The part of `initialize` after the startup snapshot point (`startup_snapshot`): what
/// this process's options, preloads and entry install.
/// Defines the `process` members the process surface and `process.release` install lazily.
pub(super) fn define_process_members(context: &mut Context<'_>) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let process_key = context.string_rooted("process");
    let process = context.get_property_rooted(global, process_key)?;
    // `process.release` is its own group: Node's warning listener reads it, and it needs
    // none of the surface script.
    let release = context.host_function(crate::host::shared_vm::operation!(
        "processReleaseInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(process, &[PROCESS_RELEASE], true, release)?;
    context.release_root(release);
    let initializer = context.host_function(crate::host::shared_vm::operation!(
        "processSurfaceInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(
        process,
        crate::modules::process_surface::LAZY_MEMBERS,
        true,
        initializer,
    )?;
    context.release_root(initializer);
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_process_surface");
    Ok(())
}
pub(in crate::host::shared_vm) fn finish_initialize(
    context: &mut Context<'_>,
) -> Result<(), RootedError> {
    initialize_process_services(context)?;
    start_interactive_if_requested(context)?;
    context.scoped(preload_modules)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_preloads");
    if node_host(context).eval_builtin_globals {
        let install = super::super::source_route(|routes| routes.eval_globals)
            .ok_or_else(|| RootedError::host("this binary evaluates no source"))?;
        context.scoped(install)?;
    }
    if context.is_module()? {
        crate::aot::prefix::arm(context)?;
        return Ok(());
    }
    run_entry(context)
}

/// The process channels, warning policy and signal handling, then IPC and cluster startup, which
/// precede all user preloads and synchronous entry.
fn initialize_process_services(context: &mut Context<'_>) -> Result<(), RootedError> {
    context.scoped(crate::modules::process_shared_vm::initialize_warning_policy)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_warning_policy");
    context.scoped(crate::modules::report_configuration_shared_vm::initialize_signal)?;
    context.scoped(crate::modules::child_process_ipc_shared_vm::activate_process)?;
    context.scoped(initialize_cluster_worker)?;
    #[cfg(feature = "profile-memory")]
    context.profile_memory_checkpoint("node_process_channels");
    Ok(())
}

/// Starts the interactive REPL when `-i` or `--interactive` asks for it and there is no entry
/// script.
fn start_interactive_if_requested(context: &mut Context<'_>) -> Result<(), RootedError> {
    let interactive = node_host(context).commonjs_entry.is_none()
        && node_state(context)
            .borrow()
            .exec_argv
            .iter()
            .any(|argument| matches!(argument.as_str(), "-i" | "--interactive"));
    if interactive {
        let start = super::super::source_route(|routes| routes.interactive).ok_or_else(|| {
            RootedError::host("this binary has no interactive REPL: it compiles no source")
        })?;
        context.scoped(start)?;
    }
    Ok(())
}

/// Runs the CommonJS entry script through `module.runMain`, or the inline entry (`-e`, `-p`)
/// when there is none.
fn run_entry(context: &mut Context<'_>) -> Result<(), RootedError> {
    if let Some(entry) = node_host(context).commonjs_entry.clone() {
        #[cfg(feature = "native-execution")]
        let filename = node_host(context)
            .module_path(&entry.path)
            .map_err(|error| RootedError::host(error.to_string()))?;
        #[cfg(not(feature = "native-execution"))]
        let filename = std::fs::canonicalize(entry.path)
            .map_err(|error| RootedError::host(error.to_string()))?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_filename_ready");
        let module = builtin!(context, "module")?;
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_module_ready");
        let run_main = get(context, module, "runMain")?;
        let filename = context.string_rooted(&filename.to_string_lossy());
        #[cfg(feature = "profile-memory")]
        context.profile_memory_checkpoint("node_entry_run_main_ready");
        crate::aot::prefix::arm(context)?;
        context.call_rooted(run_main, module, &[filename])?;
    } else {
        // An inline entry (`-e`, `-p`), which only a binary that compiles source runs.
        let install = super::super::source_route(|routes| routes.inline_entry)
            .ok_or_else(|| RootedError::host("this binary runs no inline source"))?;
        context.scoped(install)?;
    }
    Ok(())
}

/// CLI preloads execute in order through the ordinary CommonJS loader/cache.
pub(super) fn preload_modules(context: &mut Context<'_>) -> Result<(), RootedError> {
    // The shared option parser combines NODE_OPTIONS with the invocation
    // arguments, preserving repeated --require flags in startup order.
    let requires = node_state(context)
        .borrow()
        .config
        .cli
        .repeated_values()
        .find_map(|(name, values)| (name == "--require").then(|| values.to_vec()))
        .unwrap_or_default();
    let global = context.global_root()?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let undefined = context.undefined();
    for specifier in requires {
        let specifier = context.string_rooted(&specifier);
        context.call_rooted(require, undefined, &[specifier])?;
    }
    Ok(())
}
/// Run the unchanged SDK worker policy after native process IPC and require
/// exist, matching initializeClusterIPC's startup boundary.
pub(crate) fn initialize_cluster_worker(context: &mut Context<'_>) -> Result<(), RootedError> {
    let shared = node_state(context);
    let process = shared
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process module owner unavailable"))?;
    // The environment as `process.env` starts from: reading `process.env` itself would copy
    // every variable on each run that is no cluster worker. Tested before `process.argv`,
    // which a run that is no cluster worker then leaves unread.
    if !crate::modules::process_shared_vm::environment_names(context, "NODE_UNIQUE_ID") {
        return Ok(());
    }
    let argv = get(context, process, "argv")?;
    let entry = get(context, argv, "1")?;
    if !context.truthy_rooted(entry)? {
        return Ok(());
    }
    let env = get(context, process, "env")?;
    // Linked only in an image whose program names `cluster`: a cluster worker runs the
    // primary's program.
    let Some(cluster) = linked_builtin(context, "cluster")? else {
        return Ok(());
    };
    let setup = get(context, cluster, "_setupWorker")?;
    context.call_rooted(setup, cluster, &[])?;
    context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let reflect = get(context, global, "Reflect")?;
        let delete = get(context, reflect, "deleteProperty")?;
        let key = context.string_rooted("NODE_UNIQUE_ID");
        context.call_rooted(delete, reflect, &[env, key])?;
        let undefined = context.undefined();
        crate::modules::process_shared_vm::delete_env(context, undefined, &[key])?;
        Ok(())
    })
}
