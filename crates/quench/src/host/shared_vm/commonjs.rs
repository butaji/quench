//! CommonJS host policy. Guest code, objects and calls belong to the shared VM.

use super::typescript_files::TypeScriptFile;
use crate::host::EntryGoal;
use crate::modules::js::{Context, get, node_host, node_state};
use quench_runtime::{RootId, RootedError};
use std::path::{Path, PathBuf};

/// The global key of the host's builtin `require`, which host code and bootstrap scripts
/// reach builtins and Node library modules through.
pub(crate) const BOOTSTRAP_REQUIRE: &str = "\0quench:require";

// Node's public CommonJS wrapper; this is guest compilation input, not an API shim.
pub(crate) const WRAPPER_PREFIX: &str =
    "(function (exports, require, module, __filename, __dirname) { ";
pub(crate) const WRAPPER_SUFFIX: &str = "\n});";

mod builtin_modules;
mod builtins;
mod esm_require;
mod execute;
mod globals;
mod loading;
mod microtask;
mod module_record;
mod reload;
mod require_call;
mod resolve_file;
mod resolver;
mod source_kind;
mod startup;

pub(super) mod builders;
mod builtin_specifiers;
use builtin_specifiers::BUILTIN_SPECIFIERS;

use builtin_modules::*;
use builtins::*;
use esm_require::*;
use execute::*;
use globals::*;
use loading::*;
use microtask::*;
use module_record::*;
use reload::*;
use require_call::*;
use resolve_file::*;
use resolver::*;
use source_kind::*;
use startup::*;

pub(crate) use builtin_modules::{
    buffer_module, cares_binding, child_process_module, console_module, crypto_module, dns_module,
    events_module, fs_module, http_module, http2_binding, http2_module, https_module,
    module_module, net_module, path_module, perf_hooks_module, readline_module, stream_module,
    timers_promises_module, tls_module, url_module, util_module, vm_module, zlib_module,
    zlib_module_named,
};
pub(super) use builtins::refresh_module_paths;
pub(crate) use builtins::{
    binding_operations, builtin, builtin_operation_of, builtin_require, cached_native_binding,
    is_builtin_specifier, keyed_builtin, named_operation, operation_name,
};
pub(crate) use execute::{compile_public, execute_user_module, native_commonjs_source};
pub(super) use globals::initialize_process_release;
pub(crate) use globals::{
    BUILTIN_EXPORT_VALUES, FETCH_API_GLOBALS, RELEASE_MEMBERS, WEB_API_GLOBALS, WEB_STREAM_GLOBALS,
    builtin_export_values, initialize_console_global, lazy_global_get, lazy_global_set,
    navigator_get, replaceable_lazy_global_modules,
};
pub(crate) use microtask::{queue_microtask, queue_microtask_job, queue_microtask_run};
pub(crate) use module_record::{
    attach_module_cache, create_require, register_module_parent_accessors,
};
pub(crate) use reload::{hmr_loaded, hmr_replace};
pub(crate) use require_call::require_for_module;
pub(super) use require_call::{module_run_main, require};
pub(crate) use resolver::{
    entry_path, resolve_from_parent, resolve_kept, with_commonjs_resolver, with_import_resolver,
};
pub(super) use resolver::{exact_file_path, resolve, resolve_paths};
pub(super) use source_kind::{failed_wrapper_goal_parsed, text_facts_cache};
pub(crate) use source_kind::{
    package_scope_files, script_body, source_kind, source_kind_of_real_bytes, source_text,
};
pub(crate) use startup::install_inline_entry;
pub(super) use startup::{finish_initialize, initialize};

#[cfg(test)]
mod builtin_table_tests {
    use super::is_builtin_specifier;
    use crate::modules::module_shared_vm::BUILTIN_MODULES;

    /// Builtins of the targeted Node release the export table knows and Quench does not load,
    /// so does not list either.
    const NOT_LISTED: &[&str] = &["bench", "bench/reporters", "stream/iter", "zlib/iter"];

    #[test]
    fn every_public_builtin_loads_bare_and_with_the_node_prefix() {
        for name in BUILTIN_MODULES {
            if !name.starts_with("node:") {
                assert!(is_builtin_specifier(name), "{name}");
            }
            let prefixed = if name.starts_with("node:") {
                (*name).to_owned()
            } else {
                format!("node:{name}")
            };
            assert!(is_builtin_specifier(&prefixed), "{prefixed}");
        }
    }

    #[test]
    fn node_only_builtins_need_the_prefix() {
        for name in BUILTIN_MODULES
            .iter()
            .filter_map(|name| name.strip_prefix("node:"))
        {
            assert!(!is_builtin_specifier(name), "{name}");
        }
    }

    #[test]
    fn the_export_table_names_only_public_builtins() {
        let exports: std::collections::BTreeMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../builtin_esm_exports.json")).unwrap();
        for name in exports
            .keys()
            .map(String::as_str)
            .filter(|name| !NOT_LISTED.contains(name))
        {
            let prefixed = format!("node:{name}");
            assert!(
                BUILTIN_MODULES.contains(&name) || BUILTIN_MODULES.contains(&prefixed.as_str()),
                "{name}"
            );
        }
    }
}
