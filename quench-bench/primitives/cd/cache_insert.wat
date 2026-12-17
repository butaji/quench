(module
  (memory 1)
  ;; Each interned key addresses a presence flag followed by its value.
  (func $load (param $key i32) (param $value i32) (result i32)
    (if (i32.eqz (i32.load (local.get $key)))
      (then
        (i32.store offset=4 (local.get $key) (local.get $value))
        (i32.store (local.get $key) (i32.const 1))))
    (i32.load offset=4 (local.get $key)))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 0) (i32.const 0))
    (call $load (i32.const 0) (select (i32.const 26) (i32.const 24) (local.get $arg)))))
