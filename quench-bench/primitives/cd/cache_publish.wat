(module
  (memory 1)
  ;; Key zero addresses the cache slot. Owner at 4, child at 8.
  (func $initialize (param $owner i32) (param $child i32) (param $value i32)
    (i32.store (local.get $child) (local.get $value)))
  (func $load (param $key i32) (param $value i32) (result i32)
    (if (i32.eqz (i32.load (local.get $key)))
      (then
        (i32.store (i32.const 4) (i32.const 8))
        (i32.store (local.get $key) (i32.load (i32.const 4)))
        (call $initialize (i32.const 4) (i32.load (i32.const 4)) (local.get $value))
        (i32.store (local.get $key) (i32.load (i32.const 4)))))
    (i32.load (i32.load (local.get $key))))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 0) (i32.const 0))
    (call $load (i32.const 0) (select (i32.const 26) (i32.const 24) (local.get $arg)))))
