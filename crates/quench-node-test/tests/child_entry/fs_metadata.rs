//! Node child-process conformance tests: fs metadata.

use super::*;
regression!(module_path_to_file_url_uses_guest_cwd_and_original_resolver_hooks);
regression!(posix_resolve_validates_only_consumed_paths_and_queries_cwd_lazily);
regression!(filesystem_relative_paths_follow_chdir_without_repository_aliases);
regression!(filesystem_metadata_file_urls_validate_scheme_host_and_encoded_separators);

#[test]
fn filesystem_metadata_callback_exceptions_escape_without_second_delivery() {
    for method in ["stat", "lstat", "statfs"] {
        for missing in [false, true] {
            let source = format!(
                child_source!("filesystem_metadata_callback_exceptions_escape_without_second_delivery.js"),
                method = method,
                path = if missing {
                    "'/quench-metadata-missing-'+process.pid"
                } else {
                    "'/'"
                },
            );
            compare_node_source(&source, &[], Duration::from_secs(15));
        }
    }
}
regression!(file_url_conversion_observes_url_like_getters_options_and_primordials);
regression!(file_url_byte_conversion_preserves_raw_paths_forgiving_escapes_and_hooks);

#[cfg(unix)]
#[test]
fn filesystem_metadata_paths_preserve_bytes_validation_and_option_getter_order() {
    use std::os::unix::ffi::OsStringExt;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory
            .path()
            .join(std::ffi::OsString::from_vec(vec![0xff])),
        b"raw",
    )
    .unwrap();
    std::fs::write(directory.path().join("x"), b"xxx").unwrap();
    std::fs::write(directory.path().join("y"), b"yyyyyyy").unwrap();
    let source = format!(
        "const directory={:?};\n",
        directory.path().to_str().unwrap()
    ) + child_source!("filesystem_metadata_paths_preserve_bytes_validation_and_option_getter_order.js");
    compare_node_source(&source, &[], Duration::from_secs(15));
}

#[cfg(target_os = "linux")]
regression!(filesystem_metadata_relative_paths_follow_directory_identity_after_rename_and_unlink);
regression!(filesystem_statfs_results_share_node_constructor_prototypes_and_field_descriptors);
regression!(application_fs_utility_names_do_not_adopt_node_library_types_or_state);

#[test]
fn file_url_module_imports_share_plain_aliases_and_preserve_query_identity() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("sibling.mjs"),
        "globalThis.siblingLoads=(globalThis.siblingLoads||0)+1;export const sibling={};",
    )
    .unwrap();
    let dependency = directory.path().join("module # ü.mjs");
    std::fs::write(&dependency,"import {sibling} from './sibling.mjs';export {sibling};export const id=globalThis.moduleLoads=(globalThis.moduleLoads||0)+1;export let live=1;export function increment(){live++}export const url=import.meta.url;").unwrap();
    let url = url::Url::from_file_path(&dependency).unwrap().to_string();
    let entry = directory.path().join("entry.mjs");
    std::fs::write(&entry, file_url_entry_source(&url)).unwrap();
    compare_node_command(
        |command| {
            command.arg(&entry);
        },
        Duration::from_secs(20),
    );
}

fn file_url_entry_source(url: &str) -> String {
    format!(
        child_source!("file_url_entry_source.js"),
        literal = serde_json::to_string(url).unwrap()
    )
}

node_test! { fs_glob_uses_original_policy_and_real_dirent_types_across_all_three_apis, "test-fs-original-glob-policy.js" }

node_test! { filesystem_glob_policy_defers_promises_dependencies_and_preserves_data_descriptors, "test-fs-promises-glob-lazy-policy.js", &["--expose-internals", "--no-warnings"] }

node_test! { filesystem_readdir_sync_uses_sdk_policy_with_raw_names_and_recursive_native_layout, "test-fs-readdir-sdk-policy.js", &["--expose-internals", "--no-warnings"] }

node_test! { fs_internal_module_stat_follows_links_returns_errno_and_resolves_node_cwd, "test-fs-internal-module-stat.js", &["--expose-internals", "--no-warnings"] }
