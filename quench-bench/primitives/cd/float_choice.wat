(module
  (memory 1)
  (func $scale (param $x f64) (result f64)
    (f64.mul (local.get $x) (f64.const 2)))
  (func (export "reduce") (param $present i32) (result i32)
    (f64.store (i32.const 0)
      (select (f64.const 13.5) (f64.const 11.5) (local.get $present)))
    (select (i32.const 26) (i32.const 24)
      (f64.gt (call $scale (f64.load (i32.const 0))) (f64.const 25)))))
