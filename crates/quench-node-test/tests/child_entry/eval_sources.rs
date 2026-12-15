//! Node child-process conformance tests: eval sources.

use super::*;

node_test! { fused_field_reads_preserve_each_getter_operation_source, "test-fused-field-source-positions.js" }

node_test! { indirect_eval_script_identity_preserves_origins_fresh_values_templates_and_realm_isolation, "test-indirect-eval-script-identity.js" }

node_test! { static_blocks_retain_strict_eval_super_receiver_and_separate_var_contexts, "test-static-block-context.js" }

node_test! { native_contextify_scripts_compile_once_keep_template_sites_and_return_global_functions, "test-native-contextify-owned-script.js", &["--expose-internals", "--no-warnings", "--expose-gc"] }
