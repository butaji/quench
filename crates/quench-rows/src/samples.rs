//! The deterministic operand sample the row-family laws run over: the IEEE and ECMAScript edge values every Number
//! operation must agree with its oracle on. No randomness, so a failing pair is the same on every run.

/// The edge values of a Number operand: the zeros (signed), the unit values, the int32 bounds and the first integer
/// past them, NaN, both infinities, a fraction, and a magnitude no int32 holds.
pub const EDGE_NUMBERS: [f64; 12] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    i32::MIN as f64,
    i32::MAX as f64,
    2_147_483_648.0,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    0.5,
    1e300,
];

/// 2^32, the span an int32 wraps across.
const TWO_POW_32: f64 = 4_294_967_296.0;

/// ECMAScript ToInt32 of a Number: NaN and the infinities are 0, otherwise the truncated value modulo 2^32, read as
/// a signed 32-bit integer.
pub fn to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let wrapped = value.trunc().rem_euclid(TWO_POW_32);
    (wrapped as u32) as i32
}
