use crate::compiled::diagnostics::{DumpSite, dump_native_code, native_dump_directory};
use quench_runtime::vm::jit_backend::NativeCompileRejection;
use crate::compiled::lane_method_ext::publish_body;
use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::function::{Body, BodySpec, build_region};
use crate::compiled::lane_compile::LaneDependencies;
use crate::compiled::region_facts::StableFacts;
use crate::compiled::tier_policy::Tiers;
use crate::compiled::{
    CompiledOsrRegion, LaneHelpers, LoopRegion, NativeFieldLoad,
    Observation, lane_unit, };
use crate::compiled_ext_traits::*;
use quench_runtime::code_dependencies::Invalidation;
use crate::compiled::osr_compile::base_pending::loop_pending;
use crate::compiled::osr_compile::loop_shapes::*;
use crate::compiled::osr_compile::pending::PendingOsrRegionOps1;
use crate::compiled::DirectCallee;
use crate::compiled::osr_compile::calls::{CallCode, RegionCalls};
use quench_runtime::bytecode::{FieldLookup, Function, ResidualProgram};
use quench_runtime::vm::global_facts::GlobalTable;
use quench_runtime::vm::engine_types::OsrFacts;

use crate::compiled_unit_tests::compiled_osr_compile_tests::osr_run;

/// A method call in a loop region calls the method its site reads, and a prototype's method replaced after the region
/// was built is the one the next calls run: the site read's value (the callee the direct row checks) follows the
/// prototype's slot, so the replaced method's result is seen from the change on.
#[test]
fn a_replaced_prototype_method_is_called_after_the_region_was_built() {
    let (output, _) =
        quench_runtime::jit_mode::with_mode(quench_runtime::JitMode::BaseOnly, || {
            osr_run(
                "function Proto() {}
         Proto.prototype.m = function (x) { return x + 1; };
         function run(n) {
           var o = new Proto(), s = 0;
           var repl = function (x) { return x + 2; };
           for (var i = 0; i < n; i++) {
             if (i === 150000) Proto.prototype.m = repl;
             s = (s + o.m(i & 1023)) | 0;
           }
           return s;
         }
         print(run(200000));",
                "run",
            )
        });
    let expected: i64 = (0..200_000i64)
        .map(|i| (i & 1023) + if i < 150_000 { 1 } else { 2 })
        .sum();
    assert_eq!(output, vec![expected.to_string()]);
}
