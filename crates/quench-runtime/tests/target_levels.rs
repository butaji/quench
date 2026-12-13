#![cfg(feature = "jit")]

use quench_runtime::vm::jit_backend::{CompileLevel, target_isa_at, target_isa_level};
use std::sync::Arc;

#[test]
fn identical_cranelift_pipelines_share_the_target() {
    for (option, level) in [
        ("none", CompileLevel::Quick),
        ("speed", CompileLevel::Optimized),
        ("speed_and_size", CompileLevel::SpeedAndSize),
    ] {
        let isa = target_isa_at(option).unwrap();
        assert!(Arc::ptr_eq(&isa, &target_isa_level(level).unwrap()));
        assert_eq!(isa.flags().opt_level(), level.opt_level());
    }
    assert!(target_isa_at("unknown").is_none());
    let quick = target_isa_level(CompileLevel::Quick).unwrap();
    let large = target_isa_level(CompileLevel::Large).unwrap();
    assert_eq!(quick.flags().opt_level(), large.flags().opt_level());
    assert_ne!(
        quick.flags().regalloc_algorithm(),
        large.flags().regalloc_algorithm()
    );
}
