(module
  (memory 1)
  (func $make (param $n i32) (result i32)
    (i32.store (i32.const 4) (local.get $n))
    (i32.store (i32.const 8) (i32.const 12))
    (i32.const 4))
  (func (export "reduce") (param $arg i32) (result i32)
    (i32.store (i32.const 12) (i32.const 2))
    (i32.store (i32.const 0) (call $make
      (select (i32.const 26) (i32.const 24) (local.get $arg))))
    (i32.load (i32.load (i32.const 0)))))
