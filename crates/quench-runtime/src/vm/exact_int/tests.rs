use super::*;

fn bare_vm() -> Vm {
    Vm::new(crate::host::SystemHost)
}

#[test]
fn exact_int64_float_cmp_boundaries() {
    assert_eq!(exact_int64_float_cmp(0, f64::NAN), None);
    assert_eq!(exact_int64_float_cmp(i64::MIN, f64::NEG_INFINITY), Some(Ordering::Greater));
    assert_eq!(exact_int64_float_cmp(i64::MAX, f64::INFINITY), Some(Ordering::Less));
    assert_eq!(exact_int64_float_cmp(i64::MIN, -9223372036854775808.0), Some(Ordering::Equal));
    assert_eq!(exact_int64_float_cmp(i64::MAX, 9223372036854775808.0), Some(Ordering::Less));
    let two53 = 1i64 << 53;
    assert_eq!(exact_int64_float_cmp(two53, two53 as f64), Some(Ordering::Equal));
    assert_eq!(exact_int64_float_cmp(two53 + 1, two53 as f64), Some(Ordering::Greater));
    assert_eq!(exact_int64_float_cmp(two53 - 1, two53 as f64), Some(Ordering::Less));
    assert_eq!(exact_int64_float_cmp(-two53 - 1, -(two53 as f64)), Some(Ordering::Less));
    assert_eq!(exact_int64_float_cmp(1, 1.5), Some(Ordering::Less));
    assert_eq!(exact_int64_float_cmp(-1, -1.5), Some(Ordering::Greater));
    assert_eq!(exact_int64_float_cmp(0, -0.0), Some(Ordering::Equal));
}

#[test]
fn floor_div_rem_and_shifts() {
    assert_eq!(floor_div_i64(-5, 2), Some(-3));
    assert_eq!(floor_rem_i64(-5, 2), Some(1));
    assert_eq!(floor_div_i64(5, -2), Some(-3));
    assert_eq!(floor_rem_i64(5, -2), Some(-1));
    assert_eq!(floor_div_i64(5, 0), None);
    assert_eq!(floor_rem_i64(5, 0), None);
    assert_eq!(floor_div_i64(i64::MIN, -1), Some(i64::MIN));
    assert_eq!(floor_rem_i64(i64::MIN, -1), Some(0));
    assert_eq!(floor_div_f64(-5.0, 2.0), -3.0);
    assert_eq!(floor_rem_f64(-5.0, 2.0), 1.0);
    assert_eq!(Shift::<true>.exact(1, 63), i64::MIN);
    assert_eq!(Shift::<false>.exact(i64::MIN, 63), 1);
    assert_eq!(Shift::<true>.exact(-1, 64), 0);
    assert_eq!(Shift::<false>.exact(-1, -64), 0);
}

#[test]
fn exact_int64_value_equality() {
    let mut vm = bare_vm();
    let big = vm.exact_int64((1i64 << 53) + 1);
    let exact_double = Value::from_float_bits64(((1i64 << 53) as f64).to_bits());
    let big_pow = vm.exact_int64(1i64 << 53);
    assert!(!vm.value_equal(big, exact_double));
    assert!(vm.value_equal(big_pow, exact_double));
    assert_eq!(vm.value_compare_exact(big, exact_double), Some(Ordering::Greater));
    let nan = Value::from_float_bits64(f64::NAN.to_bits());
    assert!(!vm.value_equal(nan, nan));
    assert!(vm.value_equal(Value::integer(3), Value::from_float_bits64(3.0_f64.to_bits())));
    let min_val = vm.exact_int64(i64::MIN);
    assert!(vm.is_exact_integer(min_val));
    assert!(!vm.is_exact_integer(Value::from_float_bits64(3.0_f64.to_bits())));
}

#[test]
fn exact_int64_extended_binary_ops() {
    let mut vm = bare_vm();
    let p = ResidualProgram::default();
    assert!(vm.extended_binary(&p, BINARY_OP_FLOOR_DIVIDE, Value::integer(5), Value::integer(0)).is_err());
    let div = vm.extended_binary(&p, BINARY_OP_FLOAT_DIV, Value::integer(10), Value::integer(2)).unwrap();
    assert!(!vm.is_exact_integer(div));
    assert_eq!(div.as_number(), Some(5.0));
}
