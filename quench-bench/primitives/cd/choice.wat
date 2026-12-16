(module
  (func (export "capacity") (param $choose_integer i32) (result i32)
    (local $n f64)
    (if (local.get $choose_integer)
      (then (local.set $n (f64.convert_i32_s (i32.const 6))))
      (else (local.set $n (f64.const 10.5))))
    (f64.gt (local.get $n) (f64.const 9))))
