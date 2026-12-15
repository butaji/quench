//! The compiled tiers' tests, mounted from `quench-compiled`, whose own build has no test binary.
//! Each module keeps its file under `crates/quench-compiled/src`. Production items the tests need
//! are `test_visible` (or `pub`) there, and each mounted file imports its engine-side paths explicitly
//! (`crate::compiled::...`, `crate::compiled_ext_traits::*`) instead of `super::*`.
#![allow(unused_imports)]

/// Compiled-tier regressions, by domain.
#[path = "compiled_tests.rs"]
pub(crate) mod compiled_tests;

/// The code generator's own tests (`quench-compiled`'s `jit_backend`), mounted here so they run with the engine.
#[cfg(feature = "jit")]
#[path = "../../quench-emit/src/jit_backend/tests.rs"]
pub(crate) mod jit_backend_tests;

#[cfg(all(feature = "jit", target_arch = "x86_64"))]
#[path = "../../quench-emit/src/jit_backend/vendor_patch_tests.rs"]
pub(crate) mod jit_backend_vendor_patch_tests;

#[cfg(feature = "jit")]
#[path = "../../quench-emit/src/jit_backend/branch_shape_tests.rs"]
pub(crate) mod jit_backend_branch_shape_tests;

#[cfg(not(feature = "jit"))]
#[path = "../../quench-emit/src/jit_backend/execution_only_tests.rs"]
pub(crate) mod jit_backend_execution_only_tests;

#[path = "../../quench-compiled/src/native_object/tests.rs"]
pub(crate) mod native_object_tests;

#[cfg(feature = "jit")]
#[path = "../../quench-compiled/src/regexp_native/tests.rs"]
pub(crate) mod regexp_native_tests;

#[path = "../../quench-compiled/src/compiled/lane_sites/code_flow_tests.rs"]
pub(crate) mod compiled_code_flow_tests;

#[path = "../../quench-compiled/src/compiled/stable_fact_tests.rs"]
pub(crate) mod compiled_stable_fact_tests;

#[path = "../../quench-compiled/src/compiled/wasm_global_tests.rs"]
pub(crate) mod compiled_wasm_global_tests;

#[path = "../../quench-compiled/src/compiled/base_body/tests.rs"]
pub(crate) mod compiled_base_body_tests;

#[path = "../../quench-compiled/src/compiled/base_body/forms.rs"]
pub(crate) mod compiled_base_body_forms;

/// The base-region tests' shared imports.
#[path = "../../quench-compiled/src/compiled/base_region/fixtures.rs"]
pub(crate) mod compiled_base_region_fixtures;

#[path = "../../quench-compiled/src/compiled/base_region/region_tests.rs"]
pub(crate) mod compiled_base_region_region_tests;

#[path = "../../quench-compiled/src/compiled/base_region/call_plan/tests.rs"]
pub(crate) mod compiled_base_region_call_plan_tests;

#[path = "../../quench-compiled/src/compiled/base_region/call_plan/inline/tests.rs"]
pub(crate) mod compiled_base_region_call_plan_inline_tests;

#[path = "../../quench-compiled/src/compiled/base_region/link/tests.rs"]
pub(crate) mod compiled_base_region_link_tests;

#[path = "../../quench-compiled/src/compiled/base_region/repr/tests.rs"]
pub(crate) mod compiled_base_region_repr_tests;

#[path = "../../quench-compiled/src/compiled/base_region/steps/tests.rs"]
pub(crate) mod compiled_base_region_steps_tests;

#[path = "../../quench-compiled/src/compiled/base_region/tile/tests.rs"]
pub(crate) mod compiled_base_region_tile_tests;

#[cfg(target_arch = "x86_64")]
#[path = "../../quench-compiled/src/compiled/base_rows/tests.rs"]
pub(crate) mod compiled_base_rows_tests;

#[path = "../../quench-compiled/src/compiled/code_heap/tests.rs"]
pub(crate) mod compiled_code_heap_tests;

#[path = "../../quench-compiled/src/compiled/facts/decode_ratchet.rs"]
pub(crate) mod compiled_facts_decode_ratchet;

#[path = "../../quench-compiled/src/compiled/facts/ranges_tests.rs"]
pub(crate) mod compiled_facts_ranges_tests;

#[path = "../../quench-compiled/src/compiled/facts/tests.rs"]
pub(crate) mod compiled_facts_tests;

#[path = "../../quench-compiled/src/compiled/lane_compile/ahead.rs"]
pub(crate) mod compiled_lane_compile_ahead;

#[path = "../../quench-compiled/src/compiled/lane_compile/tests.rs"]
pub(crate) mod compiled_lane_compile_tests;

#[path = "../../quench-compiled/src/compiled/lane_unit/tests.rs"]
pub(crate) mod compiled_lane_unit_tests;

#[cfg(all(feature = "jit", target_arch = "x86_64"))]
#[path = "../../quench-compiled/src/compiled/object_slots/emit/ir_predict_tests.rs"]
pub(crate) mod compiled_object_slots_emit_ir_predict_tests;

/// The `Emit` tests' shared imports.
#[cfg(feature = "jit")]
#[path = "../../quench-compiled/src/compiled/object_slots/emit/fixtures.rs"]
pub(crate) mod compiled_object_slots_emit_fixtures;

#[cfg(feature = "jit")]
#[path = "../../quench-compiled/src/compiled/object_slots/emit/tier_homomorphism_tests.rs"]
pub(crate) mod compiled_object_slots_emit_tier_homomorphism_tests;

#[path = "../../quench-compiled/src/compiled/object_slots/tests.rs"]
pub(crate) mod compiled_object_slots_tests;

#[path = "../../quench-compiled/src/compiled/osr_compile/math_replacement_tests.rs"]
pub(crate) mod compiled_osr_compile_math_replacement_tests;

#[path = "../../quench-compiled/src/compiled/osr_compile/method_tests.rs"]
pub(crate) mod compiled_osr_compile_method_tests;

#[path = "../../quench-compiled/src/compiled/osr_compile/tests.rs"]
pub(crate) mod compiled_osr_compile_tests;

#[path = "../../quench-compiled/src/compiled/wasm_stitch_tests.rs"]
pub(crate) mod compiled_wasm_stitch_tests;

#[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")))]
#[path = "../../quench-compiled/src/compiled/guard_aarch64_tests.rs"]
pub(crate) mod compiled_guard_aarch64_tests;

#[path = "../../quench-compiled/src/compiled/declared_checks_tests.rs"]
pub(crate) mod compiled_declared_checks_tests;

#[path = "../../quench-compiled/src/compiled/lane_facts_tests.rs"]
pub(crate) mod compiled_lane_facts_tests;

#[path = "../../quench-compiled/src/compiled/regions_tests.rs"]
pub(crate) mod compiled_regions_tests;

#[path = "../../quench-compiled/src/compiled/residuals_tests.rs"]
pub(crate) mod compiled_residuals_tests;

#[path = "../../quench-compiled/src/compiled/site_posterior_tests.rs"]
pub(crate) mod compiled_site_posterior_tests;

#[path = "../../quench-compiled/src/compiled/indirect_profile_tests.rs"]
pub(crate) mod compiled_indirect_profile_tests;

#[path = "../../quench-compiled/src/compiled/instance_context_tests.rs"]
pub(crate) mod compiled_instance_context_tests;

#[path = "../../quench-compiled/src/compiled/loop_model_tests.rs"]
pub(crate) mod compiled_loop_model_tests;

#[path = "../../quench-compiled/src/compiled/closed_code/float_live_tests.rs"]
pub(crate) mod compiled_closed_code_float_live_tests;

#[path = "../../quench-compiled/src/compiled/closed_code/trivial_params_tests.rs"]
pub(crate) mod compiled_closed_code_trivial_params_tests;

#[path = "../../quench-compiled/src/compiled/exit_protocol_tests.rs"]
pub(crate) mod compiled_exit_protocol_tests;

#[path = "../../quench-compiled/src/compiled/base_region/adds_tests.rs"]
pub(crate) mod compiled_base_region_adds_tests;

#[path = "../../quench-compiled/src/compiled/base_region/declared_tests.rs"]
pub(crate) mod compiled_base_region_declared_tests;

#[path = "../../quench-compiled/src/compiled/base_region/resume_tests.rs"]
pub(crate) mod compiled_base_region_resume_tests;

/// The stencils' layout numbers (`quench-bjit/stencils/layout.rs`), mounted once for the layout tests
/// (`base_rows` and `base_region::call_plan`): the file mounts `staged/value_encoding.rs`, whose
/// `#[no_mangle]` static may be defined only once in a crate.
#[allow(dead_code)]
#[path = "../../quench-bjit/stencils/layout.rs"]
pub(crate) mod stencil_layout;
