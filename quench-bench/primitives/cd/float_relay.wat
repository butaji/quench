(module
  (memory 1)
  (func $scale (param $x f64) (result f64)
    (f64.mul (local.get $x) (f64.const 2)))
  (func (export "reduce") (param $present i32) (result i32)
    (f64.store (i32.const 0)
      (f64.div (select (f64.const 27) (f64.const 23) (local.get $present)) (f64.const 2)))
    (select (i32.const 26) (i32.const 24)
      (f64.gt (call $scale (f64.load (i32.const 0))) (f64.const 25)))))
