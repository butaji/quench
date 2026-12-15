//! Node child-process conformance tests: assertions gc.

use super::*;
regression!(assertion_exception_objects_share_strict_property_comparison);
regression!(exposed_gc_preserves_weak_targets_until_job_checkpoint);

node_test! { scalar_assertion_guards_preserve_aliases_metadata_success_effects_and_failure_policy, "test-assert-scalar-guards.js" }
