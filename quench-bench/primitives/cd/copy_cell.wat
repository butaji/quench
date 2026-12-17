(module
  (memory 1)
  (func (export "reduce") (param $arg i32) (result i32)
    (local $n i32)
    (local.set $n (select (i32.const 5) (i32.const 3) (local.get $arg)))
    ;; Cell a starts at byte 0 and cell b at byte 32.
    (i32.store (i32.const 0) (i32.const 10))
    (i32.store (i32.const 32) (i32.const 10))
    (i32.store (i32.add (i32.const 0) (i32.mul (local.get $n) (i32.const 4))) (local.get $n))
    (i32.store (i32.add (i32.const 32) (i32.mul (local.get $n) (i32.const 4)))
      (i32.load (i32.add (i32.const 0) (i32.mul (local.get $n) (i32.const 4)))))
    (i32.load (i32.add (i32.const 32) (i32.mul (local.get $n) (i32.const 4)))))
)
