(module
  (memory 1)
  (func $initialize (param $owner i32) (param $child i32) (param $n i32)
    (i32.store (local.get $child) (local.get $n)))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 0) (i32.const 4))
    (call $initialize (i32.const 0) (i32.load (i32.const 0))
      (select (i32.const 26) (i32.const 24) (local.get $arg)))
    (i32.load (i32.load (i32.const 0)))))
