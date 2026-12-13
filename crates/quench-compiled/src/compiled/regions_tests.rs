use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use cranelift_codegen::ir::{AliasRegion, AliasRegionData, MemFlagsData};
use quench_runtime::staged::region::{Access, Mutability, Region};

use crate::compiled::regions::*;

#[test]
fn every_access_is_trusted_and_tagged_with_its_region_number() {
    for region in Region::ALL {
        for access in [region.mutable(), region.readonly()] {
            let data = flags(access);
            assert!(data.notrap() && data.aligned());
            assert_eq!(
                data.alias_region(),
                Some(AliasRegion::from_u32(*region as u32))
            );
        }
    }
}

#[test]
fn only_a_readonly_access_may_move() {
    for region in Region::ALL {
        let (mutable, readonly) = (flags(region.mutable()), flags(region.readonly()));
        assert!(!mutable.readonly() && !mutable.can_move());
        assert!(readonly.readonly() && readonly.can_move());
    }
}

#[test]
fn a_function_declares_each_region_at_its_number() {
    let mut function = ir::Function::new();
    declare_regions(&mut function);
    assert_eq!(function.dfg.alias_regions.len(), Region::ALL.len());
    for region in Region::ALL {
        let handle = AliasRegion::from_u32(*region as u32);
        assert_eq!(function.dfg.alias_regions[handle].user_id, *region as u32);
    }
}
