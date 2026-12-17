(module
  (memory 1)
  ;; A nonzero function handle denotes a published factory.
  (func $initialize (param $module i32) (param $exports i32)
    (i32.store (local.get $exports) (i32.const 1)))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 0) (i32.const 4))
    (call $initialize (i32.const 0) (i32.load (i32.const 0)))
    (select (select (i32.const 26) (i32.const 24) (local.get $arg))
      (i32.const 0) (i32.load (i32.load (i32.const 0))))))
