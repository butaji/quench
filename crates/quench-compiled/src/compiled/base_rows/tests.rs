use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled_ext_traits::*;
use quench_bjit::Stencil;
use quench_bjit::numeric::{Place, library};
use quench_runtime::staged::Form;
use quench_bjit::catalog;
use quench_bjit::numeric::row_names;

mod stencil_units {
    include!("../../../../quench-bjit/stencils/units.rs");
}

/// The conversions the stencils make of a binary64's bits are the runtime's own of its value.
#[test]
fn stencil_units_match() {
    let samples = unit_samples();
    for value in samples {
        assert_eq!(
            stencil_units::to_int32(value),
            quench_runtime::units::to_int32(value),
            "ToInt32 of {value}"
        );
        let clamped = if value.is_nan() {
            0
        } else {
            value
                .clamp(f64::from(u8::MIN), f64::from(u8::MAX))
                .round_ties_even() as u64
        };
        assert_eq!(
            stencil_units::clamp_u8(value.to_bits()),
            clamped,
            "clamp of {value}"
        );
        assert_eq!(
            stencil_units::clamp_u8(value.to_bits()),
            u64::from(quench_runtime::value::number_to_uint8_clamp(value)),
            "ToUint8Clamp of {value}"
        );
    }
}

/// The float samples of the unit conversions: the edges of the int32 and uint8 ranges, the rounding
/// ties and the non-finite values.
fn unit_samples() -> [f64; 29] {
    [
        0.0,
        -0.0,
        0.5,
        -0.5,
        1.0,
        1.5,
        -1.5,
        2.5,
        254.5,
        255.0,
        255.5,
        256.0,
        0.499_999_999_999_999_94,
        0.500_000_000_000_000_1,
        2_147_483_648.0,
        -2_147_483_649.0,
        4_294_967_295.0,
        4_294_967_296.5,
        1e10,
        -1e10,
        9_007_199_254_740_993.0,
        1e19,
        1e300,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ]
}
